//! The third-person view of a conversation, and JC in it.

use super::*;

pub struct Puppet {
    pub(super) root: Entity,
    pub(super) mesh: std::sync::Arc<dx_level::actors::AnimMesh>,
    pub(super) parts: Vec<dx_level::actors::MeshPart>,
    pub(super) handles: Vec<Handle<Mesh>>,
    pub(super) seq: (usize, usize, f32),
    pub(super) t: f32,
    pub(super) face: crate::actors::Face,
    /// Signature of the dynamic light last put on it (0 = lit by the level's lights only, as built).
    pub(super) lit: u64,
    pub(super) lit_t: f32,
}

#[derive(Default)]
pub struct ViewState {
    pub(super) puppet: Option<Puppet>,
    pub(super) was_third: bool,
}

/// PlayerCalcView in a third-person conversation: the ConCamera shot; JC's body stands where the player is,
/// breathing, turned to the one he's talking to.
#[allow(clippy::too_many_arguments)]
pub fn con_view_system(
    mut commands: Commands,
    time: Res<Time>,
    level: Res<LevelRes>,
    player: Res<Player>,
    mut cams: ParamSet<(
        Single<(&mut Transform, &mut FlyCam), Without<SkyCam>>,
        Single<&mut Transform, With<SkyCam>>,
    )>,
    mut vm: Single<&mut Visibility, With<crate::weapons::ViewModelRoot>>,
    (mut assets, mut images, mut meshes, mut materials): (
        ResMut<RuntimeAssets>,
        ResMut<Assets<Image>>,
        ResMut<Assets<Mesh>>,
        ResMut<Assets<StandardMaterial>>,
    ),
    mut map_gen: Local<u64>,
    mut st: Local<ViewState>,
) {
    // A new map (loader.rs): start this system's per-map state over.
    if crate::loader::new_map(&mut map_gen) {
        *st = Default::default();
    }
    let _prof = crate::prof::scope("consys::con_view_system");
    let lvl = &level.0;
    let shot = {
        let mut g = lock();
        let Some(s) = g.as_mut() else { return };
        // (A forced cut-scene conversation leaves the camera to the CameraPoints.)
        let third = s.play.as_ref().is_some_and(|p| !p.first_person && !p.forced);
        if !third {
            None
        } else {
            // JC faces whoever started it.
            let target = s
                .play
                .as_ref()
                .map(|p| p.invoke)
                .and_then(|w| s.actors.get(&w))
                .map(|a| a.pos);
            if let (Some(t), Some(me)) = (target, s.actors.get_mut(&Who::Player)) {
                let to = t - me.pos;
                me.yaw = to.y.atan2(to.x);
                me.eye = player.stand_eye;
            }
            // (Fields borrowed apart: the camera reads the actors while it moves itself - no copy of them.)
            let ConState { actors, play, .. } = s;
            let shot = play.as_mut().unwrap().cam.calculate(lvl, actors, 0);
            let me = actors.get(&Who::Player).cloned().unwrap_or_default();
            Some((shot, me))
        }
    };
    let Some((shot, me)) = shot else {
        if let Some(p) = st.puppet.take() {
            commands.entity(p.root).try_despawn();
        }
        if st.was_third {
            st.was_third = false;
        }
        return;
    };
    vm.set_if_neq(Visibility::Hidden);
    if !st.was_third {
        st.was_third = true;
        // DeusExPlayer state Conversation, Begin: LookAtActor(startActor); SetRotation(DesiredRotation).
        let mut c = cams.p0();
        c.1.yaw = -(me.yaw as f32) - std::f32::consts::FRAC_PI_2;
        c.1.pitch = 0.0;
    }
    let jc_skel = crate::skeletal::enabled() && crate::skeletal::body_for(&crate::travel::jc_mesh()).is_some();
    // JC: with Skeletal Characters his rebuilt (mirror / third-person) body stands in (thirdperson::camera_layers
    // shows it), so the face in a conversation is the same as in play.
    if jc_skel {
        if let Some(p) = st.puppet.take() {
            commands.entity(p.root).try_despawn();
        }
    }
    let rot = [0, norm_yaw(me.yaw / UU), 0];
    let m = dx_level::actors::rotator_to_bevy_mat3(rot);
    let quat = Quat::from_mat3(&Mat3::from_cols(
        Vec3::from(m[0]),
        Vec3::from(m[1]),
        Vec3::from(m[2]),
    ));
    let loc = player.body.location;
    let tr = Vec3::from(dx_level::ue_to_bevy(loc.as_vec3().to_array()));
    if st.puppet.is_none() && !jc_skel {
        let d = crate::travel::jc_defaults(&mut assets.classes);
        let root = commands
            .spawn((
                Transform::from_translation(tr).with_rotation(quat),
                Visibility::default(),
            ))
            .id();
        let map = |p: [f32; 3]| dx_level::ue_to_bevy(p);
        if let Some((lm, parts, handles)) = crate::weapons::spawn_mesh_parts(
            &crate::travel::jc_mesh(),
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
            // JC's animated mesh (every frame of every sequence) is built once per mesh: rebuilt at each conversation's
            // start it was a ~20 ms hitch.
            let am = {
                static PUPPET_MESH: std::sync::Mutex<Option<(String, std::sync::Arc<dx_level::actors::AnimMesh>)>> =
                    std::sync::Mutex::new(None);
                // (Mod switches change what a mesh name loads: the overrides' generation is part of the key.)
                let key = format!("{}|{}", crate::travel::jc_mesh(), unreal_pkg::classes::override_generation());
                let mut g = PUPPET_MESH.lock().unwrap_or_else(|e| e.into_inner());
                match g.as_ref() {
                    Some((k, m)) if *k == key => m.clone(),
                    _ => {
                        let m = std::sync::Arc::new(dx_level::actors::anim_mesh(&lm));
                        *g = Some((key, m.clone()));
                        m
                    }
                }
            };
            let seq = am
                .seqs
                .iter()
                .find(|s| s.name.eq_ignore_ascii_case("BreatheLight"))
                .map(|s| {
                    (
                        s.start_frame.max(0) as usize,
                        s.num_frames.max(1) as usize,
                        s.rate,
                    )
                })
                .unwrap_or((0, 1, 10.0));
            let at = loc.as_vec3().to_array();
            for (pi, h) in handles.iter().enumerate() {
                if let Some(mut mm) = meshes.get_mut(h) {
                    mm.insert_attribute(
                        Mesh::ATTRIBUTE_COLOR,
                        dx_level::actors::light_part(&parts[pi], at, rot, 1.0, &lvl.lights),
                    );
                }
            }
            st.puppet = Some(Puppet {
                root,
                mesh: am,
                parts,
                handles,
                seq,
                t: 0.0,
                face: Default::default(),
                lit: 0,
                lit_t: 0.0,
            });
        } else {
            commands.entity(root).try_despawn();
        }
    }
    if let Some(p) = st.puppet.as_mut() {
        p.t += time.delta_secs();
        commands
            .entity(p.root)
            .insert(Transform::from_translation(tr).with_rotation(quat));
        let (start, frames, rate) = p.seq;
        let f = (p.t * rate.max(1.0)) % frames.max(1) as f32;
        // DeusExPlayer.LipSynch while JC speaks his lines.
        p.face.talking = true;
        p.face.phoneme = mouth(Who::Player);
        let face = crate::actors::update_face(&mut p.face, &p.mesh, time.delta_secs());
        let still = p
            .mesh
            .seqs
            .iter()
            .find(|s| s.name.eq_ignore_ascii_case("Still"))
            .map_or(0, |s| s.start_frame.max(0) as usize);
        // Dynamic light on JC too (the conversation key light, a muzzle flash): relit while one reaches him, and
        // back to the level's light when none does.
        p.lit_t -= time.delta_secs();
        if p.lit_t <= 0.0 {
            p.lit_t = 0.1;
            let at = loc.as_vec3().to_array();
            let near = crate::dynlight::dynamic_near(at, 64.0);
            if near || p.lit != 0 {
                crate::dynlight::with_lights_at(lvl, at, 40.0, |lights| {
                    let sig = if near { crate::dynlight::light_sig(lights, at, rot[1] as u64 & 0xffff).max(1) } else { 0 };
                    if sig != p.lit {
                        p.lit = sig;
                        for (pi, h) in p.handles.iter().enumerate() {
                            if let Some(mut m) = meshes.get_mut(h) {
                                let c = if near {
                                    dx_level::actors::light_part(&p.parts[pi], at, rot, 1.0, lights)
                                } else {
                                    dx_level::actors::light_part(&p.parts[pi], at, rot, 1.0, &lvl.lights)
                                };
                                m.insert_attribute(Mesh::ATTRIBUTE_COLOR, c);
                            }
                        }
                    }
                });
            }
        }
        for (pi, h) in p.handles.iter().enumerate() {
            if let Some(mut m) = meshes.get_mut(h) {
                let pos: Vec<[f32; 3]> = p.parts[pi]
                    .vert_ids
                    .iter()
                    .map(|&v| {
                        let mut q = p.mesh.sample(start, frames, f, v as usize);
                        if let Some(k) = &face {
                            let o = crate::actors::face_offset(&p.mesh, k, still, v as usize);
                            for i in 0..3 {
                                q[i] += o[i];
                            }
                        }
                        dx_level::ue_to_bevy(q)
                    })
                    .collect();
                m.insert_attribute(Mesh::ATTRIBUTE_POSITION, pos);
            }
        }
    }
    // The shot.
    if env_on!("DXVIEW_CONCAMLOG") {
        println!("CONCAM t {:.3} dt {:.3} shot {:?} jc {:.1?}", time.elapsed_secs(), time.delta_secs(), shot.map(|(l, r)| (l.as_vec3(), r)), loc.as_vec3());
    }
    if let Some((cl, cr)) = shot {
        let d = rot_vec(cr);
        let dir = Vec3::new(d.x as f32, d.z as f32, d.y as f32);
        let rotq = Transform::IDENTITY.looking_to(dir, Vec3::Y).rotation;
        {
            let mut c = cams.p0();
            c.0.translation = Vec3::from(dx_level::ue_to_bevy(cl.as_vec3().to_array()));
            c.0.rotation = rotq;
        }
        cams.p1().rotation = rotq;
    }
}
