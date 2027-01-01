//! The weapon a pawn holds, as seen in the world.

use super::*;

/// The weapon a pawn holds, drawn in its hand.
#[derive(Component)]
pub struct HeldModel {
    pub root: Entity,
    pub flash: Option<Entity>,
    pub parts: Vec<dx_level::actors::MeshPart>,
    pub handles: Vec<Handle<Mesh>>,
    pub scale: f32,
    pub relight: f32,
    /// Where it was last lit (Unreal units) and whether a dynamic light reached it then: a weapon that hasn't
    /// moved and has no dynamic light near is not re-lit (re-uploading its mesh for nothing).
    pub lit_at: Option<([f32; 3], bool)>,
    /// dynlight::light_sig of the lights it was last lit with.
    pub lit_sig: Option<u64>,
    /// Weapon class this model shows; a different weapon in hand rebuilds it.
    pub class: String,
    /// A player's body: the mods showing on it (attach.rs bits); a change rebuilds it.
    pub wmods: u8,
}

/// Weapons pawns dropped (class, where): spawned as pickups.
#[derive(Resource, Default)]
pub struct WeaponDrops(pub Vec<(String, DVec3)>);

/// Lit flares thrown by the player (Flare.LightFlare): where from and how fast.
#[derive(Resource, Default)]
pub struct FlareThrows(pub Vec<(DVec3, DVec3)>);

/// Flares people threw.
pub(crate) static THEIR_FLARES: std::sync::Mutex<Vec<(DVec3, DVec3)>> = std::sync::Mutex::new(Vec::new());

/// Unreal space to Bevy space as a matrix (axis swap and unit scale), and the axis swap alone.
pub(super) fn swap() -> Mat3 {
    Mat3::from_cols(Vec3::X, Vec3::Z, Vec3::Y)
}

/// Give armed pawns a weapon model and keep it on the hand's attachment triangle every frame.
#[allow(clippy::too_many_arguments)]
pub fn npc_weapon_models(
    mut commands: Commands,
    time: Res<Time>,
    level: Res<LevelRes>,
    mut assets: ResMut<RuntimeAssets>,
    mut images: ResMut<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut new: Query<(Entity, &Npc, Option<&mut HeldSpare>), Without<HeldModel>>,
    mut held: Query<(Entity, &Npc, &Animated, &Transform, &mut HeldModel, Option<&mut HeldSpare>), Without<HeldRoot>>,
    mut roots: Query<(&mut Transform, &mut Visibility), With<HeldRoot>>,
    (mut flashes, mut shells, mut seed, blockers): (
        Query<&mut crate::weapons::MuzzleFlashPart>,
        ResMut<crate::destruct::Shells>,
        Local<u64>,
        Res<Blockers>,
    ),
    skels: Query<&crate::skeletal::SkelBody>,
) {
    let _prof = crate::prof::scope("ai::npc_weapon_models");
    let mut built_now = 0usize;
    for (e, npc, spare) in &mut new {
        let Some(w) = npc.weapon.as_ref() else {
            continue;
        };
        // Put away earlier: show that model again.
        let wmods_now = npc.net_player.map_or(0, crate::netplay::remote_wmods);
        if let Some(mut spare) = spare {
            if let Some(i) = spare.0.iter().position(|m| m.class == w.class && m.wmods == wmods_now) {
                let mut m = spare.0.swap_remove(i);
                m.relight = 0.0;
                m.lit_at = None;
                m.lit_sig = None;
                commands.entity(e).insert(m);
                continue;
            }
        }
        let Some(mesh) = w.third_mesh.clone() else {
            continue;
        };
        // A few new models a frame (each is mesh geometry + mod fitting, ~2 ms): a map's guards all drawing at
        // once made one long frame; the rest come in over the next frames.
        if built_now >= HELD_BUILDS_PER_FRAME {
            continue;
        }
        built_now += 1;
        let mut d = assets.classes.defaults(&w.class).to_vec();
        // Augmentique: a skin for this owner's weapon (WeaponSkinManager.SetDefaultSkin).
        let npc_class = level.0.actors.get(npc.actor).map(|a| a.class.clone()).unwrap_or_default();
        // A player's body: the skin he chose for that weapon (deathmatch characters).
        let skin = match npc.net_player.and_then(|p| crate::deathmatch::remote_skin(p, &w.class)) {
            Some(s) => s,
            None => crate::augmentique::npc_skin(&npc_class, &w.class),
        };
        crate::augmentique::apply_weapon_skin(&mut d, &w.class, &skin, false);
        let root = commands
            .spawn((Transform::default(), Visibility::Hidden, HeldRoot))
            .id();
        commands.entity(e).add_child(root);
        let map = |p: [f32; 3]| ue_to_bevy(p);
        if let Some((_m, parts, handles)) = spawn_mesh_parts(
            &mesh,
            1.0,
            &d,
            &mut assets,
            &mut images,
            &mut meshes,
            &mut materials,
            &mut commands,
            root,
            &map,
            None,
        ) {
            let flash = if w.muzzle_flash {
                crate::weapons::add_muzzle_flash(
                    &mut commands,
                    &mut assets,
                    &mut images,
                    &mut materials,
                    root,
                    &parts,
                    &handles,
                    None,
                    None,
                )
            } else {
                None
            };
            // A player's body: the mods on his gun show on it.
            let wmods = npc.net_player.map_or(0, crate::netplay::remote_wmods);
            crate::attach::third_person(&mut commands, &mut meshes, &mut materials, root, &parts, wmods);
            commands.entity(e).insert(HeldModel {
                root,
                flash,
                parts,
                handles,
                scale: w.third_scale,
                relight: 0.0,
                lit_at: None,
                lit_sig: None,
                class: w.class.clone(),
                wmods,
            });
        } else {
            commands.entity(root).try_despawn();
            // Remember that this pawn has nothing drawable so we stop trying.
            commands.entity(e).insert(HeldModel {
                root: Entity::PLACEHOLDER,
                flash: None,
                parts: Vec::new(),
                handles: Vec::new(),
                scale: 1.0,
                relight: 1.0e9,
                lit_at: None,
                lit_sig: None,
                class: w.class.clone(),
                wmods: 0,
            });
        }
    }
    let dt = time.delta_secs();
    let mut relit_now = 0usize;
    for (e, npc, an, tf, mut hm, spare) in &mut held {
        let mods_changed =
            npc.net_player.is_some_and(|p| crate::netplay::remote_wmods(p) != hm.wmods && hm.root != Entity::PLACEHOLDER);
        // Switched weapons (SwitchToBestWeapon): put this model away (hidden, kept for switching back); the one
        // for the new weapon comes next frame.
        if npc.weapon.as_ref().map(|w| w.class.as_str()) != Some(hm.class.as_str()) || mods_changed {
            commands.entity(e).remove::<HeldModel>();
            if hm.root == Entity::PLACEHOLDER {
                continue;
            }
            if mods_changed {
                commands.entity(hm.root).try_despawn();
                continue;
            }
            if let Ok((_, mut vis)) = roots.get_mut(hm.root) {
                vis.set_if_neq(Visibility::Hidden);
            }
            let kept = HeldModel {
                root: hm.root,
                flash: hm.flash,
                parts: std::mem::take(&mut hm.parts),
                handles: std::mem::take(&mut hm.handles),
                scale: hm.scale,
                relight: 0.0,
                lit_at: None,
                lit_sig: None,
                class: std::mem::take(&mut hm.class),
                wmods: hm.wmods,
            };
            match spare {
                Some(mut sp) => {
                    if sp.0.len() >= HELD_SPARES {
                        let old = sp.0.remove(0);
                        commands.entity(old.root).try_despawn();
                    }
                    sp.0.push(kept);
                }
                None => {
                    commands.entity(e).insert(HeldSpare(vec![kept]));
                }
            }
            continue;
        }
        if npc.just_fired {
            if let Some(mut f) = hm.flash.and_then(|e| flashes.get_mut(e).ok()) {
                f.left = 0.1;
            }
            // MuzzleFlashLight: a MuzzleFlash light at Location + view x CollisionRadius x 2 for 0.1 s.
            if npc.weapon.as_ref().is_some_and(|w| w.muzzle_flash) {
                let at = dx_level::bevy_to_ue(tf.translation.to_array());
                let c = DVec3::new(at[0] as f64, at[1] as f64, at[2] as f64);
                let fwd = DVec3::new(npc.yaw.cos(), npc.yaw.sin(), 0.0);
                crate::fx::muzzle(c + fwd * (npc.params.radius + 24.0) + DVec3::Z * npc.params.height * 0.4, fwd, false);
                crate::wisp::world_shot(c + fwd * (npc.params.radius + 20.0) + DVec3::Z * npc.params.height * 0.4, fwd);
                crate::dynlight::flash(
                    c + DVec3::new(npc.yaw.cos(), npc.yaw.sin(), 0.0) * npc.params.radius * 2.0,
                    crate::fx::flash_light(),
                    0.1,
                );
            }
            if let Some(w) = npc.weapon.as_ref() {
                if let Some(class) = crate::destruct::shell_for(
                    npc.ammo.as_deref(),
                    w.silenced || w.noise_level < 0.1,
                ) {
                    if *seed == 0 {
                        *seed = 0xACE5;
                    }
                    // Owner.Location is the collision centre (the drawn mesh can sit off it by PrePivot).
                    let c = match blockers.list.get(npc.blocker) {
                        Some(b) => b.center,
                        None => {
                            let at = dx_level::bevy_to_ue(tf.translation.to_array());
                            DVec3::new(at[0] as f64, at[1] as f64, at[2] as f64)
                        }
                    };
                    let (pos, vel) = crate::destruct::shell_launch(
                        c,
                        npc.params.radius,
                        npc.params.height,
                        DVec3::new(npc.yaw.cos(), npc.yaw.sin(), 0.0),
                        &mut seed,
                    );
                    shells.0.push((class, pos, vel));
                }
            }
        }
        let Ok((mut rtf, mut vis)) = roots.get_mut(hm.root) else {
            continue;
        };
        let ma = &level.0.mesh_actors[an.mesh_actor];
        let Some(anim) = &ma.anim else { continue };
        let (start, frames, f) = crate::actors::current_frame(an, anim);
        let coords = if npc.state == NpcState::Dead || !npc.weapon_drawn {
            None
        } else if let Some(w) = crate::skeletal::weapon_coords(&skels, e) {
            // A rebuilt body (skeletal.rs): its own weapon triangle, skinned.
            w
        } else {
            anim.mesh.weapon_coords(start, frames, f)
        };
        let Some([o, x, y, z]) = coords else {
            vis.set_if_neq(Visibility::Hidden);
            continue;
        };
        vis.set_if_neq(Visibility::Inherited);
        // Pawn-local Unreal: p' = O * DrawScale + [X Y Z] * ThirdPersonScale * p; then into Bevy axes.
        let ds = anim.draw_scale;
        let r = Mat3::from_cols(Vec3::from(x), Vec3::from(y), Vec3::from(z)) * hm.scale;
        let s = swap();
        let lin = s * r * s;
        let t = Vec3::from(ue_to_bevy([o[0] * ds, o[1] * ds, o[2] * ds]));
        // Only a changed pose writes the transform (a write re-propagates the model's subtree).
        rtf.set_if_neq(Transform::from_matrix(Mat4::from_cols(
            lin.x_axis.extend(0.0),
            lin.y_axis.extend(0.0),
            lin.z_axis.extend(0.0),
            t.extend(1.0),
        )));
        // Light it from the static lights near the pawn now and then.
        hm.relight -= dt;
        if hm.relight <= 0.0 {
            // One gun a frame: the guards' timers all start together, and lighting a dozen dense models in the same
            // frame was a 7 ms spike twice a second. (A model not lit yet doesn't wait.)
            if hm.lit_at.is_some() && relit_now >= 1 {
                hm.relight = 0.0;
                continue;
            }
            hm.relight = 0.5;
            let at = dx_level::bevy_to_ue(tf.translation.to_array());
            let d2 = |a: [f32; 3], b: [f32; 3]| (a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2);
            let dyn_near = crate::dynlight::with_current(|c| c.iter().any(|l| d2(l.pos, at) < (l.radius + 96.0).powi(2)));
            let stale = match hm.lit_at {
                None => true,
                Some((p, was_dyn)) => dyn_near || was_dyn || d2(p, at) > 8.0 * 8.0,
            };
            if !stale {
                continue;
            }
            hm.lit_at = Some((at, dyn_near));
            crate::dynlight::with_lights_at(&level.0, at, 24.0, |lit_by| {
                // (The place by 16 units: a held gun relit for every 8 units walked looks no different.)
                let sig = crate::dynlight::light_sig(lit_by, at.map(|v| (v / 16.0).round() * 16.0), 0);
                if hm.lit_sig == Some(sig) {
                    return;
                }
                hm.lit_sig = Some(sig);
                relit_now += 1;
                for (pi, h) in hm.handles.iter().enumerate() {
                    if let Some(mut m) = meshes.get_mut(h) {
                        let c = dx_level::actors::light_part(&hm.parts[pi], at, [0, 0, 0], 1.0, lit_by);
                        m.insert_attribute(Mesh::ATTRIBUTE_COLOR, c);
                    }
                }
            });
        }
    }
}

#[derive(Component)]
pub struct HeldRoot;

/// Weapon models a pawn put away (SwitchToBestWeapon), kept hidden under the pawn: switching back shows the same
/// model again instead of rebuilding its geometry and fitting its mods (a 5-7 ms main-thread hitch each time).
#[derive(Component, Default)]
pub struct HeldSpare(pub Vec<HeldModel>);

/// New weapon models built a frame at most (see npc_weapon_models).
pub(super) const HELD_BUILDS_PER_FRAME: usize = 1;

/// Models a pawn keeps put away at most (a gun, a fallback blade, a grenade).
pub(super) const HELD_SPARES: usize = 3;
