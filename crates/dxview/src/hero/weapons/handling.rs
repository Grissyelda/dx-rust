//! Triggers, reloading, tools, scopes and animation cues.

use super::*;

/// The rounds and the trigger as weapon_system read them this frame (reload_or_fire).
#[derive(Clone, Copy)]
pub(super) struct TriggerPull {
    /// Rounds in the clip, and in the ammo box (None: the weapon takes no ammo), before this frame's changes.
    pub(super) loaded: u32,
    pub(super) pool: Option<u32>,
    /// The game has the mouse (or a test fired).
    pub(super) locked: bool,
    pub(super) pulled: bool,
}

/// perk Remote Detonation, DTS energy, and what pawns see the player doing (reactions.rs): a weapon out (BringUp's
/// WeaponDrawn), a tool at work on a lock or a device (MegaFutz).
pub(super) fn report_hands(
    cx: &WeaponCx,
    weapons: &Weapons,
    keys: &ButtonInput<KeyCode>,
    picking: &crate::movers::Picking,
    hacking: &crate::devices::Hacking,
) {
    crate::perks::set_in_hand(weapons.held.as_ref().map(|h| (h.stats.class.as_str(), h.stats.hand_to_hand)));
    set_player_ranges(weapons.held.as_ref().map(|h| { let (a, b, _) = h.stats.ranges(); (a, b) }));
    // perk Remote Detonation (DeusExPlayer.SwitchAmmo): Change Ammo with empty hands sets off the player's mines.
    if weapons.held.is_none()
        && (keys.just_pressed(KeyCode::Quote) || keys.just_pressed(KeyCode::KeyT))
        && crate::perks::has("PerkRemoteDetonation")
    {
        crate::grenades::remote_detonate();
    }
    DTS_EMPTY.store(dts_energy() && cx.ph.energy < 1.0, std::sync::atomic::Ordering::Relaxed);
    // What pawns see the player doing (reactions.rs): a weapon out (BringUp's WeaponDrawn), a tool at work on a lock
    // or a device (MegaFutz).
    {
        let drawn = weapons.held.as_ref().is_some_and(|h| {
            h.stats.class.starts_with("Weapon") && !matches!(h.state, WState::Lowering)
        });
        crate::reactions::set_weapon_drawn(drawn && !cx.ph.dead);
        let at = cx.player.body.location;
        // perk Sleight of Hand: picking and hacking send no MegaFutz.
        let sly = crate::perks::has("PerkSleightOfHand");
        crate::reactions::set_hacking((!sly && (picking.0.is_some() || hacking.job.is_some())).then_some(at));
    }
}

/// FireExtinguisher spray: halon clouds out along the view at 300 units/s, living 1.5 s, ~9 a second.
pub(super) fn halon_spray(cx: &mut WeaponCx, weapons: &mut Weapons) {
    // Fire extinguisher spray: halon clouds out along the view at 300 units/s, living 1.5 s, ~9 a second.
    if weapons.spray > 0.0 {
        weapons.spray -= cx.dt;
        weapons.spray_acc += cx.dt * 9.0;
        let eye = bevy_to_ue(cx.cam.translation.to_array());
        let eye = DVec3::new(eye[0] as f64, eye[1] as f64, eye[2] as f64);
        let f = cx.cam.forward().as_vec3();
        let fw = DVec3::new(f.x as f64, f.z as f64, f.y as f64).normalize();
        while weapons.spray_acc >= 1.0 {
            weapons.spray_acc -= 1.0;
            *cx.seed = cx
                .seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            let dir = crate::projectiles::projectile_dir(fw, 0.15, cx.seed);
            cx.launches.0.push(crate::projectiles::Launch {
                class: "HalonGas".into(),
                pos: eye + fw * cx.player.params.radius,
                dir,
                from: None,
                mult: 1.0,
                // perk Firefighter: the halon hangs longer and leaves a tenth faster.
                life: Some(if crate::perks::has("PerkFirefighter") { 2.0 } else { 1.5 }),
                scale: None,
                still: false,
                track: None,
                track_at: None,
                guide: None,
                speed: crate::perks::has("PerkFirefighter").then_some(330.0),
                ownerless: false, legendary: 0 });
        }
    }
}

/// Pickups used without raising them: from the floor (FloorConsumables) and the inventory screen's Use
/// (UseSelectedItem: inv.Activate()).
/// The clip holds `to` rounds now: the rest go to or come from what is carried.
pub(super) fn set_clip(h: &Held, cx: &mut WeaponCx, loaded: u32, to: u32) {
    let Some(a) = h.stats.ammo_class.as_ref().filter(|_| to != loaded) else { return };
    let Some(e) = cx.inv.0.ammo.iter_mut().find(|x| &x.0 == a) else { return };
    let all = e.1 + loaded;
    e.1 = all.saturating_sub(to);
    cx.clips.0.insert(h.stats.class.clone(), all - e.1);
}

/// What an overhaul's own rules for the weapon in hand (scripts/arms.rs) made of its shots and its reload, and what
/// they need to know for the next.
pub(super) fn own_rules(h: &mut Held, cx: &mut WeaponCx, loaded: u32, pool: u32) {
    use crate::scripts::arms::{self, Landed};
    if !arms::on() {
        return;
    }
    for l in arms::landed() {
        match l {
            Landed::Deco(d) => cx.deco_hits.0.push(d),
            Landed::Blood(at, dir) => cx.blood.0.push((at - dir, dir)),
            Landed::Blow(at, normal, kind) => {
                // uc: DeusExWeapon.SpawnEffectSounds
                let glass = kind == 1 && cx.level.wall_group(at.to_array(), normal.to_array()).is_some_and(|g| g.eq_ignore_ascii_case("Glass"));
                if glass {
                    crate::sound::play_player("DeusExSounds.Generic.BulletProofHit", 1.0, 1024.0);
                } else if let Some(s) = &h.stats.snd.misc[kind] {
                    crate::sound::play_player(s, 1.0, 1024.0);
                }
            }
            Landed::Anim(seq, rate, looping) => {
                if let Some(mut c) = Clip::named(&h.mesh, &seq, looping).filter(|_| h.state == WState::Reloading) {
                    c.rate *= rate;
                    h.clip = c;
                }
            }
        }
    }
    if h.stats.item || h.stats.class == "POVCorpse" {
        arms::hold(None);
        return;
    }
    // (While its script loads, the script has the count.)
    let clip = if h.state == WState::Reloading && h.phase == OWN_RELOAD { arms::now(&h.stats.class).map_or(loaded, |n| n.clip) } else { loaded };
    let (loaded, pool) = (clip, (loaded + pool).saturating_sub(clip));
    let left = if h.clip.looping { 0.0 } else { ((h.clip.frames as f32 - 1.0) / h.clip.rate.max(0.1) - h.clip.t).max(0.0) };
    arms::hold(Some(arms::Hold {
        class: h.stats.class.clone(),
        ammo: h.stats.ammo_class.clone(),
        mesh: h.mesh.clone(),
        clip: loaded,
        pool,
        clip_size: h.stats.reload_count,
        accuracy: h.stats.base_accuracy,
        recoil: h.stats.recoil,
        shot_time: h.stats.shot_time,
        reload_time: h.stats.reload_time,
        accurate_range: h.stats.accurate_range,
        instant: h.stats.instant,
        automatic: h.stats.automatic,
        projectile: h.stats.projectile_for(h.stats.ammo_class.as_deref()),
        mods: h.stats.mods.clone(),
        scope: h.stats.has_scope,
        silencer: h.stats.silenced,
        laser: h.stats.has_laser,
        zoomed: cx.zoom.0.is_some() && h.stats.has_scope,
        lasing: h.lasing,
        penetrating: h.stats.penetrating,
        hand_to_hand: h.stats.hand_to_hand,
        state: h.state,
        shooting: h.state == WState::Firing && !h.clip.done(),
        left,
    }));
}

pub(super) fn use_requests(cx: &mut WeaponCx, weapons: &mut Weapons) {
    // Ours: a consumable used straight from the floor (no room in the inventory): used without taking one.
    if let Some(class) = weapons.floor_use.take() {
        let r = activate_pickup(&class, &mut cx.ph, cx.cam, cx.player, &mut cx.launches, &mut cx.flares, &mut cx.zoom, &mut cx.charged, &mut cx.rt_assets, weapons);
        if !r.msg.is_empty() {
            cx.hud.text = r.msg;
            cx.hud.time_left = 2.0;
        }
    }
    // Use from the inventory screen (UseSelectedItem: inv.Activate()).
    if let Some(class) = weapons.use_request.take() {
        let r = activate_pickup(
            &class,
            &mut cx.ph,
            cx.cam,
            cx.player,
            &mut cx.launches,
            &mut cx.flares,
            &mut cx.zoom,
            &mut cx.charged,
            &mut cx.rt_assets,
            weapons,
        );
        if r.spray {
            weapons.spray = firefighter_spray();
            weapons.spray_acc = 1.0;
        }
        if !r.msg.is_empty() {
            cx.hud.text = r.msg;
            cx.hud.time_left = 2.0;
        }
        if r.consumed
            && cx.inv.0.use_one(&class) == 0
            && weapons
                .held
                .as_ref()
                .is_some_and(|h| h.stats.class == class)
        {
            weapons.held = None;
            cx.zoom.0 = None;
        }
    }
}

/// DeusExWeapon.Tick lock-on (bCanTrack): the lock state and the LockText line for what's in the sights; None for
/// a weapon that doesn't track (the line is cleared).
pub(super) fn track_target(h: &mut Held, cx: &WeaponCx, pawn_health: &PawnHealth) -> Option<(String, Color)> {
    // DeusExWeapon.Tick lock-on (bCanTrack): AcquireTarget traces 10000 units along the view for the first
    // decoration or pawn. A pawn within MaxRange held for LockTime (2 s untrained) locks; a different pawn breaks
    // the lock; anything else is INVALID. The timer runs back down while there's no good target.
    if !h.stats.can_track {
        return None;
    }
    let (cam, level, blockers) = (cx.cam, cx.level, cx.blockers);
    let eye = bevy_to_ue(cam.translation.to_array());
    let eye = DVec3::new(eye[0] as f64, eye[1] as f64, eye[2] as f64);
    let f = cam.forward().as_vec3();
    let fw = DVec3::new(f.x as f64, f.z as f64, f.y as f64).normalize();
    let world = World {
        level,
        blockers: &blockers.list,
        ignore: None,
        pushable: None,
        movers: Some(&cx.mv.rt),
    };
    let hit = world.trace(eye, eye + fw * 10000.0, DVec3::ZERO);
    // What's in the sights: (blocker, its range, a living pawn).
    // Nothing is aimed at during a conversation or cut scene (the camera is the scene's; with the GEP in hand the
    // speaker was "acquired", beeping and locking under the dialogue).
    let away = crate::consys::third_person() || crate::cinematic::active() || crate::computers::open();
    if away {
        h.lock_mode = 0;
        h.lock_target = None;
        h.lock_timer = 0.0;
    }
    let target = hit.actor.filter(|_| h.state != WState::Reloading && !away).map(|b| {
        let a = &level.actors[blockers.list[b].actor];
        let alive = find(&a.props, "GroundSpeed").is_some() && pawn_health.0.get(&b).is_none_or(|&hp| hp > 0.0);
        (b, blockers.list[b].center.distance(cx.player.body.location), alive)
    });
    Some(lock_on(h, target, cx.dt))
}

/// uc: NanoKeyRing.UseIt:Begin
/// uc: NanoKeyRing.UseIt.PutDown
/// uc: NanoKeyRing.StopIt:Begin
/// uc: NanoKeyRing.StopIt.PutDown
/// uc: SkilledTool.UseIt:Begin
/// uc: SkilledTool.UseIt.PutDown
/// uc: SkilledTool.StopIt:Begin
/// uc: SkilledTool.StopIt.PutDown
/// uc: SkilledTool.DownItem:Begin
/// uc: SkilledTool.DownItem.PutDown
/// uc: SkilledTool.Idle:Begin
/// uc: SkilledTool.Idle:DontPlaySelect
/// uc: SkilledTool.Idle.Timer
/// uc: SkilledTool.PlayUseAnim
/// uc: SkilledTool.StopUseAnim
/// uc: SkilledTool.PlayIdleAnim
/// uc: SkilledTool.BringUp
/// uc: SkilledTool.PutDown
/// Tool animations: NanoKeyRing.UseIt (UseBegin -> UseEnd -> idle) and SkilledTool UseBegin / UseLoop / UseEnd
/// while picking or hacking, with the tool's use loop sound.
pub(super) fn tool_anims(h: &mut Held, picking: &crate::movers::Picking, hacking: &crate::devices::Hacking) {
    // NanoKeyRing: DeusExMover.Frob calls PlayUseAnim. The ring's own UseIt state (NanoKeyRing.uc, not
    // SkilledTool's) plays UseBegin, finishes it, starts UseLoop and goes straight to StopIt, which plays UseEnd
    // and returns to Idle at DontPlaySelect (finish, then Idle1). So: UseBegin -> UseEnd -> idle (#37). Using it
    // again while UseEnd plays (StopIt isn't UseIt) starts over.
    let ring_used = KEYRING_USE.swap(false, std::sync::atomic::Ordering::Relaxed);
    if h.stats.class == "NanoKeyRing" && h.state == WState::Idle {
        let use_end = Clip::named(&h.mesh, "UseEnd", false);
        let in_end = h.using && use_end.as_ref().is_some_and(|e| e.start == h.clip.start);
        if ring_used && (!h.using || in_end) {
            h.using = true;
            if let Some(c) = Clip::named(&h.mesh, "UseBegin", false) {
                h.clip = c;
            }
        } else if h.using && h.clip.done() && !in_end {
            match use_end {
                Some(c) => h.clip = c,
                None => h.using = false,
            }
        } else if in_end && h.clip.done() {
            h.using = false;
            if let Some(c) = Clip::named(&h.mesh, "Idle1", false) {
                h.clip = c;
            }
        }
    }
    // SkilledTool: UseBegin then a looping UseLoop while picking or hacking; UseEnd when it stops.
    if matches!(h.stats.class.as_str(), "Lockpick" | "Multitool") && h.state == WState::Idle {
        let active = picking.0.is_some() || hacking.job.is_some();
        if active && !h.using {
            h.using = true;
            if let Some(c) = Clip::named(&h.mesh, "UseBegin", false) {
                h.clip = c;
            }
        } else if active && h.clip.done() && !h.clip.looping {
            if let Some(c) = Clip::named(&h.mesh, "UseLoop", true) {
                h.clip = c;
            }
        } else if !active && h.using {
            h.using = false;
            if let Some(c) = Clip::named(&h.mesh, "UseEnd", false) {
                h.clip = c;
            }
        }
    }
    // (UseIt also holds the ring's useSound as its AmbientSound for as long as it stays turned; the rattle is
    // played once per use instead - pickups.rs.)
    if h.using && h.stats.class != "NanoKeyRing" {
        if let Some(snd) = &h.stats.snd.use_loop {
            crate::sound::hold(crate::sound::key_of("tool-use"), snd, None, 0.7, 825.0, 1.0);
        }
    }
}

/// Mesh notifies partway through the firing animation: the sawed-off's rack (SawedOffCockSound), the melee blow
/// (HandToHandAttack) and the grenade leaving the hand.
pub(super) fn anim_notifies(h: &mut Held, cx: &mut WeaponCx) {
    // uc: DeusExWeapon.SawedOffCockSound
    // Shotgun mesh notify: Shoot at 0.40 calls SawedOffCockSound (the pump rack, if there's ammo left).
    if h.state == WState::Firing
        && !h.racked
        && h.clip.t * h.clip.rate >= h.clip.frames as f32 * 0.4
    {
        h.racked = true;
        let left = *cx.clips.0.get(&h.stats.class).unwrap_or(&0);
        if h.stats.kind == "WeaponSawedOffShotgun" && left > 0 {
            if let Some(s) = &h.stats.snd.select {
                crate::sound::play_player(s, 1.0, 1024.0);
            }
        }
    }
    // Hand-to-hand weapons: the mesh notify HandToHandAttack (Attack/Attack2/Attack3 at 0.5) does TraceFire.
    if h.state == WState::Firing
        && h.melee_pending
        && h.clip.t * h.clip.rate >= h.clip.frames as f32 * 0.5
    {
        h.melee_pending = false;
        let eye = bevy_to_ue(cx.cam.translation.to_array());
        let eye = DVec3::new(eye[0] as f64, eye[1] as f64, eye[2] as f64);
        let f = cx.cam.forward().as_vec3();
        let fw = DVec3::new(f.x as f64, f.z as f64, f.y as f64).normalize();
        let mut shot = ShotCx {
            level: cx.level,
            blockers: &cx.blockers.list,
            movers: &cx.mv.rt,
            player_at: cx.player.body.location,
            player_height: cx.player.params.height,
            pawn_hits: &mut cx.pawn_hits.0,
            deco_hits: &mut cx.deco_hits.0,
            blood: &mut cx.blood.0,
        };
        let before = shot.pawn_hits.len() + shot.deco_hits.len();
        if crate::scripts::arms::now(&h.stats.class).is_some() {
            crate::scripts::arms::shoot(crate::scripts::arms::Shot { eye, dir: fw, accuracy: 0.0, blockers: shot.blockers.to_vec(), launched: false });
        } else {
            melee_blow(&h.stats, &mut shot, eye, fw, None);
        }
        // Enhancement: the Dragon's Tooth runs on bioenergy, and cutting takes more than swinging.
        if h.stats.kind == "WeaponNanoSword" && dts_energy() {
            let cut = shot.pawn_hits.len() + shot.deco_hits.len() > before;
            cx.ph.energy = (cx.ph.energy - DTS_SWING - if cut { DTS_CUT } else { 0.0 }).max(0.0);
        }
        // The Nameless Mod's Moonlight Blade with its bolts on: each swing throws one and uses up a bio cell.
        // uc: WeaponMoonlightBlade.HandToHandAttack
        if h.stats.class.eq_ignore_ascii_case("WeaponMoonlightBlade") && crate::tnmweapon::moonlight_alt() {
            if let Some(i) = cx.inv.0.items.iter().position(|x| x.def.class == "BioelectricCell" && x.count > 0) {
                let left = cx.inv.0.items[i].count - 1;
                let name = cx.inv.0.items[i].def.name.clone();
                cx.inv.0.use_one("BioelectricCell");
                cx.launches.0.push(crate::projectiles::Launch {
                    class: "TNMItems.MoonlightProjectile".into(),
                    pos: eye + fw * 12.0,
                    dir: fw,
                    from: None,
                    mult: 1.0,
                    life: None,
                    scale: None,
                    still: false,
                    track: None,
                    track_at: None,
                    guide: None,
                    speed: Some(crate::tnmweapon::moonlight_speed()),
                    ownerless: false,
                    legendary: h.stats.legendary,
                });
                crate::classic_hud::client_message(&format!("{name} - {left} left"));
                crate::sound::play_player("DeusExSounds.Pickup.BioElectricHiss", 1.0, 256.0);
            }
        }
    }
    // The grenade leaves the hand halfway through the throw (or place) animation.
    if h.state == WState::Firing && h.clip.t * h.clip.rate >= h.clip.frames as f32 * 0.5 {
        if let Some(t) = h.pending_throw.take() {
            cx.grenades.0.push((t.0, t.1, t.2, None, t.3));
        }
    }
}

/// The weapon's state script moving on when its animation / timer ends: Select -> Idle, NormalFire, Reload's
/// phases, PutDown, Idle fidgets (PlayIdleAnim). False when the weapon is gone (thrown away or put down).
/// Spec (our words): a weapon brought up with an empty clip reloads at once when auto reload is on (Active); after
/// a shot, an automatic weapon fires on while the trigger is held, others wait for their animation; a melee weapon
/// that uses ammo and has none left is gone (throwing knives); then the weapon idles, playing one of its fidgets
/// (Idle1 / 2 / 3, a tenth of the time each) every three seconds.
/// uc: DeusExWeapon.Finish, DeusExWeapon.Active:Begin, DeusExWeapon.NormalFire.AnimEnd, DeusExWeapon.NormalFire:Done, DeusExWeapon.FinishFire:Begin, DeusExWeapon.Idle:Begin, DeusExWeapon.Idle.Timer, DeusExWeapon.Idle.AnimEnd, DeusExWeapon.PlayIdleAnim
pub(super) fn advance_state(h: &mut Held, cx: &mut WeaponCx, loaded: u32) -> bool {
    match h.state {
        WState::Selecting if h.clip.done() => {
            if loaded == 0 && h.stats.reload_count > 0 && !h.stats.hand_to_hand && crate::settings::auto_reload() {
                h.emptied = true;
            }
            h.state = WState::Idle;
            h.clip = Clip::named(&h.mesh, "Idle1", false).unwrap_or(h.clip.clone());
            h.timer = 3.0;
        }
        // NormalFire: Sleep(ShotTime), then FinishAnim() unless automatic.
        WState::Firing if h.timer <= 0.0 && (h.stats.automatic || h.clip.done()) => {
            if h.last_throw {
                // Hand-to-hand with ReloadCount and no ammo left: the weapon is destroyed.
                let class = h.stats.class.clone();
                cx.inv.0.use_one(&class);
                return false;
            }
            let thrown = h.stats.hand_to_hand && h.stats.projectile.is_some();
            if thrown && h.pending_throw.is_none() {
                // The next grenade comes up into the hand.
                h.state = WState::Selecting;
                h.clip = Clip::named(&h.mesh, "Select", false).unwrap_or(h.clip.clone());
            } else {
                h.state = WState::Idle;
                h.clip = Clip::named(&h.mesh, "Idle1", false).unwrap_or(h.clip.clone());
                h.timer = 3.0;
            }
        }
        // DeusExWeapon state Reload: PlayAnim ReloadBegin, LoopAnim Reload for the reload time, PlayAnim ReloadEnd,
        // then the clip is full.
        WState::Reloading if h.phase == OWN_RELOAD => {
            let now = crate::scripts::arms::now(&h.stats.class);
            if let Some(n) = &now {
                set_clip(h, cx, loaded, n.clip);
            }
            if now.is_none_or(|n| !n.reloading) {
                h.state = WState::Idle;
                h.clip = Clip::named(&h.mesh, "Idle1", false).unwrap_or(h.clip.clone());
                h.timer = 3.0;
            }
        }
        WState::Reloading if h.phase == 0 && h.clip.done() => {
            h.phase = 1;
            h.timer = h.stats.reload_time + h.stats.skill * h.stats.reload_time;
            h.clip = Clip::named(&h.mesh, "Reload", true).unwrap_or(h.clip.clone());
        }
        WState::Reloading if h.phase == 1 && h.timer <= 0.0 => {
            h.phase = 2;
            if let Some(s) = &h.stats.snd.reload_end {
                crate::sound::play_player(s, 1.0, 1024.0);
            }
            match Clip::named(&h.mesh, "ReloadEnd", false) {
                Some(c) => h.clip = c,
                None => h.phase = 3,
            }
        }
        WState::Reloading if (h.phase == 2 && h.clip.done()) || h.phase == 3 || (h.phase == 4 && h.clip.done()) => {
            if let Some(a) = h.stats.ammo_class.clone() {
                if let Some(entry) = cx.inv.0.ammo.iter_mut().find(|x| x.0 == a) {
                    let need = h.stats.reload_count.saturating_sub(loaded);
                    let take = need.min(entry.1);
                    entry.1 -= take;
                    cx.clips.0.insert(h.stats.class.clone(), loaded + take);
                }
            }
            h.state = WState::Idle;
            h.clip = Clip::named(&h.mesh, "Idle1", false).unwrap_or(h.clip.clone());
            h.timer = 3.0;
        }
        WState::Lowering if h.clip.done() => {
            return false;
        }
        // State Idle: every 3 s there's a 30% chance of one of the fidget animations (PlayIdleAnim).
        // (Not while looking through a scope: the rifle stays put at the eye.)
        WState::Idle if h.timer <= 0.0 && !h.using && cx.zoom.0.is_none() => {
            h.timer = 3.0;
            let seed = &mut *cx.seed;
            if *seed == 0 {
                *seed = 0x9E37_79B9_7F4A_7C15;
            }
            *seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            let rnd = ((*seed >> 33) as f32) / (1u64 << 31) as f32;
            let name = if rnd < 0.1 {
                Some("Idle1")
            } else if rnd < 0.2 {
                Some("Idle2")
            } else if rnd < 0.3 {
                Some("Idle3")
            } else {
                None
            };
            if let Some(c) = name.and_then(|n| Clip::named(&h.mesh, n, false)) {
                h.clip = c;
            }
        }
        _ => {}
    }
    true
}

/// Carrying a body (POVCorpse): either button throws it (DropItem). True when it was thrown (the hands are empty).
pub(super) fn throw_corpse(
    cx: &mut WeaponCx,
    weapons: &mut Weapons,
    mouse: &ButtonInput<MouseButton>,
    cursor: &CursorOptions,
    corpse_drops: &mut ResMut<CorpseDrops>,
) -> bool {
    // Carrying a body: either button throws it (DropItem): from 0.8 x radius ahead at eye height, view x 300 x
    // AugMuscle + 220 up + 40 x VRand, and the carcass spawned there gets half of it (carc.Velocity = Velocity x
    // 0.5), lying the way the player faces (Spawn takes the player's Rotation) - GitHub issue #53. Strong Body
    // Throw (Modern): the full speed, like a crate, and it slides on landing (actors::deco_physics).
    let Some(body) = weapons.corpse else {
        return false;
    };
    if !mouse.pressed(MouseButton::Left) && !mouse.pressed(MouseButton::Right) {
        weapons.corpse_armed = true;
    }
    let clicked = cursor.grab_mode == CursorGrabMode::Locked
        && weapons.corpse_armed
        && (mouse.just_pressed(MouseButton::Left) || mouse.just_pressed(MouseButton::Right))
        // A right click on a door or device frobs it instead (pickups::frob_system, ParseRightClick).
        && !(mouse.just_pressed(MouseButton::Right) && crate::frobui::body_frob());
    // A script can make the player drop it too (The Nameless Mod's hostages and Kale).
    if !clicked && !crate::carry::take_drop_body() {
        return false;
    }
    let conv = |v: Vec3| DVec3::new(v.x as f64, v.z as f64, v.y as f64).normalize();
    let fw = conv(cx.cam.forward().as_vec3());
    let seed = &mut *cx.seed;
    if *seed == 0 {
        *seed = 0x9E37_79B9_7F4A_7C15;
    }
    let mut rnd = || {
        *seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((*seed >> 33) as f64) / (1u64 << 31) as f64 * 2.0 - 1.0
    };
    let jitter = DVec3::new(rnd(), rnd(), rnd()).normalize_or_zero() * 40.0;
    let mut vel = fw * 300.0 * crate::abilities::aug_level("AugMuscle").map_or(1.0, |l| 1.25 + 0.25 * l as f64) + DVec3::new(0.0, 0.0, 220.0) + jitter;
    if !crate::carry::strong_body_throw() {
        vel *= 0.5;
    }
    let flat = DVec3::new(fw.x, fw.y, 0.0).normalize_or_zero();
    let player = cx.player;
    let pos = player.body.location
        + flat * (0.8 * player.params.radius)
        + DVec3::new(0.0, 0.0, player.eye_height);
    corpse_drops.0.push((body, pos, vel, flat.y.atan2(flat.x)));
    weapons.corpse = None;
    crate::carry::set_carried_bind("");
    weapons.held = None;
    true
}

/// A pickup in hand is used on a left click (DeusExPickup Activated states, Diegetic Healing); a scoped weapon
/// toggles its scope (ScopeToggle); anything else has no zoom. Also shows or hides the view model while zoomed.
/// False when the pickup was used up (the hands are empty).
pub(super) fn item_or_scope(
    cx: &mut WeaponCx,
    weapons: &mut Weapons,
    root: &mut Transform,
    mouse: &ButtonInput<MouseButton>,
    keys: &ButtonInput<KeyCode>,
    locked: bool,
) -> bool {
    let Some(h) = weapons.held.as_mut() else {
        return false;
    };
    // Pickups in hand: left click uses them (DeusExPickup Activated states).
    if h.stats.item {
        if h.stats.class != "Binoculars" {
            cx.zoom.0 = None;
        }
        // Looking through the scope the weapon itself is out of sight: the original's picture covers it, and the
        // Diegetic Scope has a body of its own.
        root.scale = if cx.zoom.0.is_some() {
            Vec3::ZERO
        } else {
            Vec3::ONE
        };
        // Diegetic Healing (healui.rs): a click on a part of the body overlay uses the medkit on it.
        let heal_pick = crate::healui::take_use();
        if h.state == WState::Idle && (heal_pick || (locked && mouse.just_pressed(MouseButton::Left) && !crate::healui::active())) {
            let class = h.stats.class.clone();
            let r = activate_pickup(
                &class,
                &mut cx.ph,
                cx.cam,
                cx.player,
                &mut cx.launches,
                &mut cx.flares,
                &mut cx.zoom,
                &mut cx.charged,
                &mut cx.rt_assets,
                weapons,
            );
            let (consumed, msg, weapons_spray) = (r.consumed, r.msg, r.spray);
            if weapons_spray {
                weapons.spray = firefighter_spray();
                weapons.spray_acc = 1.0;
            }
            if !msg.is_empty() {
                cx.hud.text = msg;
                cx.hud.time_left = 2.0;
            }
            if consumed {
                println!("USE {class}");
                if cx.inv.0.use_one(&class) == 0 {
                    weapons.held = None;
                    cx.zoom.0 = None;
                    root.scale = Vec3::ONE;
                    return false;
                }
            }
        }
    } else if h.stats.has_scope {
        // uc: DeusExWeapon.ScopeToggle
        // uc: DeusExWeapon.ScopeOn
        // uc: DeusExWeapon.ScopeOff
        // uc: DeusExWeapon.RefreshScopeDisplay (the scope view follows bScopeOn at its ScopeFOV)
        // ScopeToggle ('[' in the default keys): only from Idle; reloading or switching takes the scope off.
        if (keys.just_pressed(KeyCode::BracketLeft) || keys.just_pressed(KeyCode::KeyZ))
            && h.state == WState::Idle
        {
            cx.zoom.0 = if cx.zoom.0.is_some() {
                None
            } else {
                Some(h.stats.scope_fov)
            };
        }
        // DXVIEW_FORCE_SCOPE=1: look through the scope whenever the weapon is ready (screenshots).
        if env_on!("DXVIEW_FORCE_SCOPE") && h.state == WState::Idle && cx.zoom.0.is_none() {
            cx.zoom.0 = Some(h.stats.scope_fov);
        }
        // A reload takes the scope down and, once done, puts it back up if it was up (Reload: bWasZoomed).
        // uc: DeusExWeapon.Reload:Begin
        if h.state == WState::Reloading && cx.zoom.0.is_some() {
            h.rescope = true;
        }
        if h.state == WState::Idle && h.rescope {
            h.rescope = false;
            cx.zoom.0 = Some(h.stats.scope_fov);
        }
        if !matches!(h.state, WState::Idle | WState::Firing) {
            if h.state != WState::Reloading {
                h.rescope = false;
            }
            cx.zoom.0 = None;
        }
        // Looking through the scope the weapon itself is out of sight: the original's picture covers it, and the
        // Diegetic Scope has a body of its own.
        root.scale = if cx.zoom.0.is_some() {
            Vec3::ZERO
        } else {
            Vec3::ONE
        };
        // Diegetic Healing (healui.rs): a click on a part of the body overlay uses the medkit on it.
        let heal_pick = crate::healui::take_use();
        if h.state == WState::Idle && (heal_pick || (locked && mouse.just_pressed(MouseButton::Left) && !crate::healui::active())) {
            let class = h.stats.class.clone();
            let r = activate_pickup(
                &class,
                &mut cx.ph,
                cx.cam,
                cx.player,
                &mut cx.launches,
                &mut cx.flares,
                &mut cx.zoom,
                &mut cx.charged,
                &mut cx.rt_assets,
                weapons,
            );
            let (consumed, msg, weapons_spray) = (r.consumed, r.msg, r.spray);
            if weapons_spray {
                weapons.spray = firefighter_spray();
                weapons.spray_acc = 1.0;
            }
            if !msg.is_empty() {
                cx.hud.text = msg;
                cx.hud.time_left = 2.0;
            }
            if consumed {
                println!("USE {class}");
                if cx.inv.0.use_one(&class) == 0 {
                    weapons.held = None;
                    cx.zoom.0 = None;
                    root.scale = Vec3::ONE;
                    return false;
                }
            }
        }
    } else if h.stats.has_scope {
        // uc: DeusExWeapon.ScopeToggle
        // uc: DeusExWeapon.ScopeOn
        // uc: DeusExWeapon.ScopeOff
        // uc: DeusExWeapon.RefreshScopeDisplay (the scope view follows bScopeOn at its ScopeFOV)
        // ScopeToggle ('[' in the default keys): only from Idle; reloading or switching takes the scope off.
        if (keys.just_pressed(KeyCode::BracketLeft) || keys.just_pressed(KeyCode::KeyZ))
            && h.state == WState::Idle
        {
            cx.zoom.0 = if cx.zoom.0.is_some() {
                None
            } else {
                Some(h.stats.scope_fov)
            };
        }
        // DXVIEW_FORCE_SCOPE=1: look through the scope whenever the weapon is ready (screenshots).
        if env_on!("DXVIEW_FORCE_SCOPE") && h.state == WState::Idle && cx.zoom.0.is_none() {
            cx.zoom.0 = Some(h.stats.scope_fov);
        }
        // A reload takes the scope down and, once done, puts it back up if it was up (Reload: bWasZoomed).
        // uc: DeusExWeapon.Reload:Begin
        if h.state == WState::Reloading && cx.zoom.0.is_some() {
            h.rescope = true;
        }
        if h.state == WState::Idle && h.rescope {
            h.rescope = false;
            cx.zoom.0 = Some(h.stats.scope_fov);
        }
        if !matches!(h.state, WState::Idle | WState::Firing) {
            if h.state != WState::Reloading {
                h.rescope = false;
            }
            cx.zoom.0 = None;
        }
        root.scale = if cx.zoom.0.is_some() {
            Vec3::ZERO
        } else {
            Vec3::ONE
        };
    } else {
        cx.zoom.0 = None;
        root.scale = Vec3::ONE;
    }
    true
}

/// Keys for the weapon in hand: ToggleLaser, CycleAmmo (SwitchAmmo) and perk Short Fuse.
pub(super) fn weapon_keys(
    h: &mut Held,
    cx: &mut WeaponCx,
    keys: &ButtonInput<KeyCode>,
    loaded: u32,
    pending_ammo: &mut Option<(String, String)>,
    reload_mod: f32,
) {
    // Optional Fixes: a conversation turns the laser off (a stray dot stayed on the speakers).
    if h.lasing && crate::optfixes::fixes() && crate::consys::third_person() {
        h.lasing = false;
    }
    // ToggleLaser (']'): only with a laser mod fitted.
    if keys.just_pressed(KeyCode::BracketRight) && h.stats.has_laser {
        // uc: DeusExWeapon.LaserToggle (LaserOn / LaserOff: only with bHasLaser)
        // uc: DeusExWeapon.LaserOn, DeusExWeapon.LaserOff
        h.lasing = !h.lasing;
        cx.hud.text = if h.lasing {
            "Laser sight on".into()
        } else {
            "Laser sight off".into()
        };
        cx.hud.time_left = 1.5;
    }
    // The Nameless Mod's fists: Change Ammo puts on the next glove he has (WeaponFists.CycleAmmo).
    if (keys.just_pressed(KeyCode::Quote) || keys.just_pressed(KeyCode::KeyT))
        && h.stats.class.eq_ignore_ascii_case("WeaponFists")
        && crate::trestkon::active()
    {
        if let Some(ft) = crate::trestkon::cycle_fists() {
            let d = cx.rt_assets.classes.defaults("WeaponFists");
            let line = d.iter().find(|p| p.name.eq_ignore_ascii_case("strFistEquipped") && p.index == ft as u32);
            if let Some(Value::Str(t)) = line.map(|p| &p.value) {
                cx.hud.text = t.clone();
                cx.hud.time_left = 2.0;
            }
        }
        return;
    }
    // The Nameless Mod's two-mode weapons: Change Ammo flips the mode (the Moonlight Blade's bolts, both pistols).
    if (keys.just_pressed(KeyCode::Quote) || keys.just_pressed(KeyCode::KeyT)) && crate::tnmmode::active() {
        if let Some(mode) = crate::tnmweapon::cycle_mode(&h.stats.class) {
            let d = cx.rt_assets.classes.defaults(&h.stats.class);
            let text = |k: &str| match find(&d, k) {
                Some(Value::Str(t)) => t.clone(),
                _ => String::new(),
            };
            match mode {
                crate::tnmweapon::Mode::Moonlight { alt } => {
                    cx.hud.text = text(if alt { "msgSwitchedAlt" } else { "msgSwitched" });
                    if let Some(Value::Path(s)) = find(&d, "modechange") {
                        crate::sound::play_player(s, 1.0, 512.0);
                    }
                }
                crate::tnmweapon::Mode::Double { both } => {
                    // UpdateStats: both at once fire half as often and far less surely.
                    let base = weapon_stats(&h.stats.class, &d);
                    if let Some(b) = base {
                        h.stats.shot_time = if both { b.shot_time * 2.0 } else { b.shot_time };
                        h.stats.base_accuracy = if both { 0.95 } else { b.base_accuracy };
                    }
                    let mode_name = text(if both { "firemodeDoubleFireText" } else { "firemodeAltFireText" });
                    cx.hud.text = text("firemodemessage").replacen("%s", &h.stats.name, 1).replacen("%s", &mode_name, 1);
                }
            }
            cx.hud.time_left = 3.0;
            return;
        }
    }
    // uc: DeusExWeapon.CycleAmmo, DeusExWeapon.AmmoAvailable, DeusExWeapon.NumAmmoTypesAvailable
    // CycleAmmo (' in the default keys, also T): load the next ammo type this weapon takes that we have. The
    // rounds left in the clip go back to their box, then the weapon reloads with the new type.
    if (keys.just_pressed(KeyCode::Quote) || keys.just_pressed(KeyCode::KeyT) || crate::tnmaugs::take_cycle())
        && matches!(h.state, WState::Idle)
        && h.stats.ammo_names.len() > 1
    {
        let cur = h.stats.ammo_class.clone().unwrap_or_default();
        let names = h.stats.ammo_names.clone();
        let i = names.iter().position(|n| *n == cur).unwrap_or(0);
        let next = (1..names.len())
            .map(|k| names[(i + k) % names.len()].clone())
            .find(|n| cx.inv.0.ammo.iter().any(|x| &x.0 == n && x.1 > 0));
        match next {
            Some(n) => {
                if loaded > 0 {
                    match cx.inv.0.ammo.iter_mut().find(|x| x.0 == cur) {
                        Some(e) => e.1 += loaded,
                        None => cx.inv.0.ammo.push((cur.clone(), loaded)),
                    }
                }
                cx.clips.0.insert(h.stats.class.clone(), 0);
                let speed_of = |p: &str| Some(fp(&cx.rt_assets.classes.defaults(p), "Speed", 0.0)).filter(|v| *v > 0.0);
                h.stats.load_ammo(&n, reload_mod, speed_of);
                weapons_loaded_ammo_set(pending_ammo, &h.stats.class, &n);
                let pretty = crate::pickups::display_name(&mut cx.rt_assets.classes, &n);
                cx.hud.text = format!("{} now has {} loaded", h.stats.name, pretty);
                cx.hud.time_left = 2.0;
                // Reload with it straight away.
                h.state = WState::Reloading;
                if let Some(s) = &h.stats.snd.reload_begin {
                    crate::sound::play_player(s, 1.0, 1024.0);
                }
                begin_reload_clip(h);
            }
            None => {
                cx.hud.text = "No other ammo for this weapon".into();
                cx.hud.time_left = 1.5;
            }
        }
    }
    // perk Short Fuse (DeusExPlayer.ReloadWeapon): with a Demolition weapon up, Reload toggles the short fuse.
    if keys.just_pressed(KeyCode::KeyR)
        && h.stats.governing_skill.as_deref() == Some("SkillDemolition")
        && crate::perks::has("PerkShortFuse")
    {
        let on = crate::grenades::toggle_short_fuse();
        cx.hud.text = if on { "Short fuse".into() } else { "Long fuse".into() };
        cx.hud.time_left = 2.0;
        crate::sound::play_player("DeusExSounds.Generic.Beep4", 0.8, 1024.0);
    }
}

/// ReloadWeapon on R (or auto reload on an empty clip), else the trigger: the Dragon's Tooth without energy, the
/// dry fire click, or DeusExWeapon.Fire.
pub(super) fn reload_or_fire(
    h: &mut Held,
    cx: &mut WeaponCx,
    flashes: &mut Query<&mut MuzzleFlashPart>,
    keys: &ButtonInput<KeyCode>,
    aim: &crate::hud::Aim,
    tr: TriggerPull,
) {
    let TriggerPull { loaded, pool, locked, pulled } = tr;
    // uc: DeusExWeapon.CanReload
    // uc: DeusExWeapon.MustReload
    // uc: DeusExWeapon.ReloadAmmo
    // Spec (our words): a reloadable weapon may reload when it has fired from its clip and reserve ammo remains
    // (our `pool` is the reserve, the original's AmmoAmount minus what's loaded); an empty clip with reserve reloads.
    // Reload on R, or automatically when the clip is empty and ammo remains: at once after the shot that emptied it
    // (NormalFire's Begin with bAutoReload), or on the next pull.
    // uc: DeusExWeapon.NormalFire:Begin (deviation: no switch back to the first ammo type when the loaded one runs out)
    let can_reload =
        h.stats.reload_count > 0 && (loaded < h.stats.reload_count || crate::tnmmode::option("bParanoidReload") || rule!("bTrickReloading")) && pool.unwrap_or(0) > 0;
    if h.state == WState::Reloading && h.phase == OWN_RELOAD && locked && pulled && loaded > 0 {
        crate::scripts::arms::leave_off();
    }
    if h.emptied && !can_reload {
        // Nothing to reload with: the weapon just goes idle (ammo picked up later doesn't reload it by itself).
        h.emptied = false;
    }
    // (Not while its rocket is flown by wire: that would take the scope down.)
    if h.state == WState::Idle
        && can_reload
        && !crate::guided::flying()
        && (keys.just_pressed(KeyCode::KeyR) || crate::tnmaugs::take_reload() || (loaded == 0 && (h.emptied || (locked && pulled)) && crate::settings::auto_reload()))
    {
        h.emptied = false;
        h.state = WState::Reloading;
        if let Some(s) = &h.stats.snd.reload_begin {
            crate::sound::play_player(s, 1.0, 1024.0);
        }
        begin_reload_clip(h);
    } else if h.state == WState::Idle && locked && pulled && h.stats.kind == "WeaponNanoSword" && dts_energy() && cx.ph.energy < 1.0 {
        // Enhancement (Dragon's Tooth energy): no bioenergy, no blade.
        cx.hud.text = "Not enough bioelectric energy".into();
        cx.hud.time_left = 1.5;
    } else if h.state == WState::Idle
        && locked
        && pulled
        && !crate::tnmmode::active()
        && matches!(h.stats.enviro, 1 | 3 | 5)
        && crate::actors::water_at(cx.level, cx.player.body.location).is_some()
    {
        // uc: DeusExWeapon.Fire (EnviroEffective)
        // Spec (our words): a weapon that only works in air or vacuum (EnviroEffective Air / Vacuum / AirVacuum: the
        // pistol, flamethrower, GEP gun and plasma rifle) doesn't fire in a water zone; it clicks dry (melee doesn't).
        thread_local!(static LAST: std::cell::Cell<f64> = const { std::cell::Cell::new(-1.0) });
        static T0: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
        let now = T0.get_or_init(std::time::Instant::now).elapsed().as_secs_f64();
        if now - LAST.get() > 0.3 {
            LAST.set(now);
            if !h.stats.hand_to_hand {
                if let Some(s) = &h.stats.snd.misc[0] {
                    crate::sound::play_player(s, h.stats.snd.volume * 2.0, 1024.0);
                }
            }
        }
    } else if h.state == WState::Idle
        && locked
        && pulled
        && crate::tnmmode::active()
        && crate::tnmweapon::needs_air(h.stats.enviro)
        && crate::zones::no_oxygen(cx.level, cx.player.body.location)
    {
        // TNMWeapon.Fire: a weapon that needs air does nothing where there is none (msgNeedOxygen, the dry click);
        // once per message while the trigger stays down.
        if cx.hud.time_left < 1.5 {
            let d = cx.rt_assets.classes.defaults(&h.stats.class);
            if let Some(Value::Str(m)) = find(&d, "msgNeedOxygen") {
                cx.hud.text = m.clone();
                cx.hud.time_left = 2.0;
            }
            if !h.stats.hand_to_hand {
                if let Some(s) = &h.stats.snd.misc[0] {
                    crate::sound::play_player(s, h.stats.snd.volume * 2.0, 1024.0);
                }
            }
        }
    } else if h.state == WState::Idle && locked && pulled {
        let thrown = h.stats.hand_to_hand && h.stats.reload_count > 0;
        let has_round = if thrown {
            pool.unwrap_or(1) > 0
        } else {
            h.stats.hand_to_hand || h.stats.reload_count == 0 || loaded > 0
        };
        if !has_round {
            // Dry fire click.
            if !h.stats.hand_to_hand {
                if let Some(s) = &h.stats.snd.misc[0] {
                    crate::sound::play_player(s, h.stats.snd.volume * 2.0, 1024.0);
                }
            }
            cx.hud.text = "Out of ammo".into();
            cx.hud.time_left = 2.0;
        } else {
            fire_effects(h, cx, flashes, loaded);
            launch_shot(h, cx, aim);
            if crate::tnmmode::active() {
                // TNMWeapon.Fire: each shot costs standing time; the DaiKatana bites its wielder.
                if !h.stats.hand_to_hand {
                    crate::hud::shot_bloom(crate::tnmweapon::shot_bloom(h.stats.recoil, h.stats.skill));
                }
                let hurt = crate::tnmweapon::self_harm(&h.stats.class);
                if hurt > 0.0 {
                    cx.ph.damage(hurt, "Shot", DVec3::ZERO);
                }
            }
        }
    }
}
