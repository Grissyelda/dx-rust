//! Building a view model, and getting the next ones ready early.

use super::*;

/// DeusExWeapon state Reload's start: ReloadBegin (or straight into the looping Reload) for the reload time.
/// HDTP's pistol and rifle meshes have one Reload sequence and no begin / end ("bLazyAnims"): HDTP plays it once
/// at a rate that makes it last the reload time plus the vanilla begin + end (1.14 s pistol, 1.5 s rifle), and the
/// reload is done when it ends - looping it for the reload time cut it off half way.
pub(super) fn begin_reload_clip(h: &mut Held) {
    // uc: DeusExWeapon.Reload.GetReloadTime (player): ReloadTime + skill value x ReloadTime (skill values are negative).
    h.timer = h.stats.reload_time + h.stats.skill * h.stats.reload_time;
    // An overhaul's own reload: its script says when what plays and which rounds go in.
    if crate::scripts::arms::now(&h.stats.class).is_some() {
        crate::scripts::arms::reload(&h.stats.class);
        h.phase = OWN_RELOAD;
        return;
    }
    let has = |n: &str| h.mesh.seqs.iter().any(|s| s.name.eq_ignore_ascii_case(n));
    if !has("ReloadBegin") && !has("ReloadEnd") {
        if let Some(mut c) = Clip::named(&h.mesh, "Reload", false) {
            let len = c.frames as f32 / c.rate.max(0.1);
            let offset = match h.stats.kind.as_str() {
                "WeaponPistol" => 1.14,
                "WeaponRifle" => 1.5,
                _ => 0.0,
            };
            let total = (h.timer + offset).max(0.2);
            c.rate *= len / total;
            h.clip = c;
            h.phase = 4;
            // HDTP plays the reload-end sound as the animation starts.
            if let Some(s) = &h.stats.snd.reload_end {
                crate::sound::play_player(s, 1.0, 1024.0);
            }
            return;
        }
    }
    match Clip::named(&h.mesh, "ReloadBegin", false) {
        Some(c) => {
            h.clip = c;
            h.phase = 0;
        }
        None => {
            h.clip = Clip::named(&h.mesh, "Reload", true).unwrap_or(h.clip.clone());
            h.phase = 1;
        }
    }
}

pub(super) fn build_held(
    stats: WeaponStats,
    defaults: &[Property],
    loaded: Option<u32>,
    assets: &mut RuntimeAssets,
    images: &mut Assets<Image>,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    commands: &mut Commands,
    root: Entity,
    quiet: bool,
) -> Option<Held> {
    let t0 = std::time::Instant::now();
    let _log = LogOnDrop(t0, stats.class.clone());
    let probe = Held::fitted_of(&stats, false);
    let loaded = loaded.unwrap_or(stats.reload_count) > 0;
    let vd = view_defaults(&stats, defaults, probe, loaded);
    let vis = vd.as_ref().map(|_| vis_key(probe, &stats, loaded));
    let muzzle_slot = vd.as_ref().and_then(|v| v.1);
    let defaults = vd.as_ref().map(|v| v.0.as_slice()).unwrap_or(defaults);
    let (m, parts, handles) = spawn_mesh_parts(
        &stats.view_mesh.clone(),
        stats.view_scale,
        defaults,
        assets,
        images,
        meshes,
        materials,
        commands,
        root,
        &view_to_cam,
        Some(RenderLayers::layer(VIEW_LAYER)),
    )?;
    let am = Arc::new(anim_mesh(&m));
    let flash = if stats.muzzle_flash {
        add_muzzle_flash(
            commands,
            assets,
            images,
            materials,
            root,
            &parts,
            &handles,
            Some(RenderLayers::layer(VIEW_LAYER)),
            muzzle_slot.map(|m| (m, crate::hdtp::muzzle_textures(stats.automatic))),
        )
    } else {
        None
    };
    let clip = Clip::named(&am, "Select", false).unwrap_or(Clip {
        start: 0,
        frames: 1,
        rate: 1.0,
        looping: false,
        t: 0.0,
    });
    // Start in the first frame of Select (lowered, out of view) so the mesh's rest pose never flashes up for a frame.
    for (pi, hm) in handles.iter().enumerate() {
        if let Some(mut mm) = meshes.get_mut(hm) {
            let pos: Vec<[f32; 3]> = parts[pi]
                .vert_ids
                .iter()
                .map(|&v| {
                    let p = am.sample(clip.start, clip.frames, 0.0, v as usize);
                    view_to_cam([
                        p[0] * stats.view_scale,
                        p[1] * stats.view_scale,
                        p[2] * stats.view_scale,
                    ])
                })
                .collect();
            mm.insert_attribute(Mesh::ATTRIBUTE_POSITION, pos);
        }
    }
    let hdtp_mesh = crate::hdtp::is_view_mesh(&stats.class, &stats.view_mesh);
    let sight = sight_point(&am, &parts, muzzle_slot, stats.view_scale, hdtp_mesh, stats.view_offset[0] * (0.9 / DEFAULT_FOV * 100.0) * 0.9);
    if env_on!("DXVIEW_SIGHTLOG") {
        println!("for {}", stats.class);
    }
    // HDTP models are raised to a fixed spot (see place_view_model); measure their body against the middle too.
    let sight_drop = if hdtp_mesh {
        let k = 0.9 / DEFAULT_FOV * 100.0;
        let to = Vec3::new(stats.view_offset[0] * k * 0.85, 0.0, stats.view_offset[2] * k * 0.5 + 1.5);
        hdtp_clearance(&am, &parts, stats.view_scale, to)
    } else {
        0.0
    };
    if env_on!("DXVIEW_SIGHTLOG") {
        println!("SIGHT hdtp drop {sight_drop:.2} for {}", stats.class);
    }
    // DeusExWeapon BringUp: Owner.PlaySound(SelectSound, SLOT_None,,, 1024).
    if let Some(snd) = stats.snd.select.as_ref().filter(|_| !quiet) {
        crate::sound::play_player(snd, stats.snd.volume, 1024.0);
    }
    Some(Held {
        emptied: false,
        rescope: false,
        sight,
        sight_drop,
        shown: Vec::new(),
        tween: None,
        tween_len: VIEW_TWEEN,
        bash: None,
        bash_hit: false,
        last_pose: None,
        stats,
        mesh: am,
        parts,
        handles,
        state: WState::Selecting,
        clip,
        timer: 0.0,
        relight: 0.0,
        phase: 0,
        flash,
        vis,
        using: false,
        lasing: false,
        pending_throw: None,
        last_throw: false,
        lock_mode: 0,
        lock_timer: 0.0,
        lock_target: None,
        target_range: 0.0,
        beep_timer: 0.0,
        racked: true,
        melee_pending: false,
        flame_shots: 0,
    })
}

/// Visible Attachments: rebuild the view model's sections when a mod is fitted to the weapon in hand or its laser
/// is switched (the animation and weapon state carry on).
#[allow(clippy::too_many_arguments)]
pub fn visattach_refit_system(
    mut commands: Commands,
    mut weapons: ResMut<Weapons>,
    mut assets: ResMut<RuntimeAssets>,
    mut images: ResMut<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    root: Single<Entity, With<ViewModelRoot>>,
    children: Query<&Children>,
    clips: Res<Clips>,
    mut dev: Local<bool>,
) {
    // Dev aid: DXVIEW_WEAPON_MODS="WeaponPistol=scope,laser,silencer,lasing;..." fits mods at start.
    // (Kept fitted: a new map's reset clears the mods, and the weapon in hand takes them too.)
    let _ = &mut dev;
    if let Some(v) = env_val!("DXVIEW_WEAPON_MODS") {
        for one in v.split(';') {
            if let Some((c, list)) = one.split_once('=') {
                let c = c.trim();
                if !weapons.mods.contains_key(c) {
                    let m = weapons.mods.entry(c.to_string()).or_default();
                    m.scope |= list.contains("scope");
                    m.laser |= list.contains("laser");
                    m.silencer |= list.contains("silencer");
                }
                if let Some(h) = weapons.held.as_mut().filter(|h| h.stats.class == c) {
                    h.stats.scope_or(list.contains("scope"), list.contains("laser"), list.contains("silencer"));
                }
            }
        }
    }
    let lasing_dev = env_val!("DXVIEW_WEAPON_MODS").is_some_and(|v| v.contains("lasing"));
    let w = &mut *weapons;
    if lasing_dev {
        if let Some(h) = w.held.as_mut() {
            h.lasing = h.stats.has_laser;
        }
    }
    let Some(h) = w.held.as_mut() else { return };
    let Some(old) = h.vis.clone() else { return };
    // A mod fitted to the weapon in hand (inventory screen) shows at once (WeaponMod.ApplyMod sets the flag on the
    // weapon itself).
    if let Some(m) = w.mods.get(&h.stats.class) {
        h.stats.has_scope |= m.scope;
        h.stats.silenced |= m.silencer;
        h.stats.has_laser |= m.laser;
    }
    let now = h.fitted();
    let loaded = clips.0.get(&h.stats.class).copied().unwrap_or(h.stats.reload_count) > 0;
    let key = vis_key(now, &h.stats, loaded);
    if key == old {
        return;
    }
    let base = assets.classes.defaults(&h.stats.class);
    let Some((d, muzzle_slot)) = view_defaults(&h.stats, &base, now, loaded) else { return };
    let Some((_, parts, handles)) = spawn_mesh_parts(
        &h.stats.view_mesh.clone(),
        h.stats.view_scale,
        &d,
        &mut assets,
        &mut images,
        &mut meshes,
        &mut materials,
        &mut commands,
        *root,
        &view_to_cam,
        Some(RenderLayers::layer(VIEW_LAYER)),
    ) else {
        return;
    };
    // The old sections go (the new ones aren't children yet: their commands are still queued).
    if let Ok(ch) = children.get(*root) {
        for c in ch.iter() {
            commands.entity(c).try_despawn();
        }
    }
    // Pose the new sections where the old ones were this frame.
    for (pi, hm) in handles.iter().enumerate() {
        let f = h.clip.frame();
        if let Some(mut mm) = meshes.get_mut(hm) {
            let pos: Vec<[f32; 3]> = parts[pi]
                .vert_ids
                .iter()
                .map(|&v| {
                    let p = h.mesh.sample(h.clip.start, h.clip.frames, f, v as usize);
                    let sc = h.stats.view_scale;
                    view_to_cam([p[0] * sc, p[1] * sc, p[2] * sc])
                })
                .collect();
            mm.insert_attribute(Mesh::ATTRIBUTE_POSITION, pos);
        }
    }
    h.flash = if h.stats.muzzle_flash {
        add_muzzle_flash(
            &mut commands,
            &mut assets,
            &mut images,
            &mut materials,
            *root,
            &parts,
            &handles,
            Some(RenderLayers::layer(VIEW_LAYER)),
            muzzle_slot.map(|m| (m, crate::hdtp::muzzle_textures(h.stats.automatic))),
        )
    } else {
        None
    };
    h.parts = parts;
    h.handles = handles;
    h.last_pose = None;
    h.shown.clear();
    h.tween = None;
    h.relight = 0.0;
    h.vis = Some(key);
}

/// Builds each weapon and tool the player carries once, tiny and out of the way in front of the view-model camera,
/// for a few frames after a map loads or something new is picked up: its textures are read and uploaded, its
/// meshes made and its render pipelines compiled then, so drawing it later doesn't stall (HDTP's high-resolution
/// weapons froze the game for seconds the first time they came out).
#[allow(clippy::too_many_arguments)]
pub fn prewarm_view_models_system(
    mut commands: Commands,
    inv: Res<PlayerInventory>,
    weapons: Res<Weapons>,
    mut assets: ResMut<RuntimeAssets>,
    mut images: ResMut<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    root: Single<Entity, With<ViewModelRoot>>,
    mut done: Local<std::collections::HashSet<String>>,
    mut cur: Local<Option<(Entity, u32)>>,
    mut map_gen: Local<u64>,
    mut frames: Local<u32>,
    level: Res<crate::LevelRes>,
    mut warmed_len: Local<usize>,
) {
    if crate::loader::new_map(&mut map_gen) {
        *frames = 0;
        *warmed_len = usize::MAX;
        done.clear();
        if let Some((e, _)) = cur.take() {
            if let Ok(mut ec) = commands.get_entity(e) {
                ec.try_despawn();
            }
        }
    }
    // Not on the title map or the intro (the player's kit there is only for show), and not during cut scenes: wait.
    // A few frames in (a cut scene has started by then) and only where JC can actually draw a weapon.
    *frames = frames.saturating_add(1);
    // Nothing left to warm (until a pickup adds to the inventory): the common case, before any work.
    if inv.0.items.len() == *warmed_len && cur.is_none() {
        return;
    }
    // Weapons still to warm: the Classic / Modern switch's frozen frame waits for them (their pipelines would
    // otherwise compile while the new look is on show).
    if !env_on!("DXVIEW_NO_PREWARM") && !crate::cinematic::active() {
        crate::remaster::not_ready();
    }
    if env_on!("DXVIEW_NO_PREWARM")
        || *frames < 20
        || crate::menus::intro_map()
        || crate::cinematic::active()
        || crate::util::starts_with_ci(&level.0.name, "00_intro")
        || crate::util::starts_with_ci(&level.0.name, "99_endgame")
    {
        return;
    }
    if let Some((e, n)) = cur.as_mut() {
        *n += 1;
        if *n >= 3 {
            if let Ok(mut ec) = commands.get_entity(*e) {
                ec.try_despawn();
            }
            *cur = None;
        }
        return;
    }
    let held = weapons.held.as_ref().map(|h| h.stats.class.as_str());
    let next = inv
        .0
        .items
        .iter()
        .map(|i| i.def.class.as_str())
        .find(|c| !done.contains(*c) && held != Some(c));
    let Some(class) = next.map(str::to_owned) else {
        *warmed_len = inv.0.items.len();
        return;
    };
    done.insert(class.clone());
    let d = assets.classes.defaults(&class);
    let Some(mut stats) = weapon_stats(&class, &d) else { return };
    if let Some(m) = weapons.mods.get(&class) {
        apply_mods(&mut stats, m);
    }
    let t0 = std::time::Instant::now();
    let warm = commands
        .spawn((
            // A speck in the middle of the view: drawn (so its pipelines and textures get made) but never seen.
            Transform::from_xyz(0.0, 0.0, -0.3).with_scale(Vec3::splat(0.0002)),
            Visibility::Visible,
        ))
        .id();
    commands.entity(*root).add_child(warm);
    let _ = build_held(stats, &d, None, &mut assets, &mut images, &mut meshes, &mut materials, &mut commands, warm, true);
    if env_on!("DXVIEW_PROF") {
        println!("prewarm: {class} in {:.0} ms", t0.elapsed().as_secs_f64() * 1000.0);
    }
    *cur = Some((warm, 0));
}
