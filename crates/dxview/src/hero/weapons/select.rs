//! Choosing what to hold and putting it away.

use super::*;

/// Number keys pick a belt slot; weapons are raised, the previous one lowered first.
#[allow(clippy::too_many_arguments)]
pub fn select_system(
    mut commands: Commands,
    keys: Res<ButtonInput<KeyCode>>,
    inv: Res<PlayerInventory>,
    mut weapons: ResMut<Weapons>,
    mut assets: ResMut<RuntimeAssets>,
    mut images: ResMut<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    root: Single<Entity, With<ViewModelRoot>>,
    children: Query<&Children>,
    mut clips: ResMut<Clips>,
    mut scripted: ResMut<ScriptedInput>,
    (carrying, hacking, wheel, mouse, time): (
        Res<crate::carry::Carrying>,
        Res<crate::devices::Hacking>,
        Res<bevy::input::mouse::AccumulatedMouseScroll>,
        Res<ButtonInput<MouseButton>>,
        Res<Time>,
    ),
) {
    let _prof = crate::prof::scope("weapons::select_system");
    if hacking.keypad.is_some() || crate::mphud::skills_open() {
        return; // digits go to the keypad / HUDMultiSkills
    }
    const KEYS: [(KeyCode, usize); 10] = [
        (KeyCode::Digit1, 1),
        (KeyCode::Digit2, 2),
        (KeyCode::Digit3, 3),
        (KeyCode::Digit4, 4),
        (KeyCode::Digit5, 5),
        (KeyCode::Digit6, 6),
        (KeyCode::Digit7, 7),
        (KeyCode::Digit8, 8),
        (KeyCode::Digit9, 9),
        (KeyCode::Digit0, 0),
    ];
    let mut injected = scripted.select.take();
    // (An overhaul's longer belt has - and = for its last two.)
    if inv.0.belt_slots() > 10 && !crate::tnmmode::active() {
        for (k, slot) in [(KeyCode::Minus, 10), (KeyCode::Equal, 11)] {
            if keys.just_pressed(k) {
                injected = Some(slot);
            }
        }
    }
    // DXVIEW_SELECT=<belt slot>: that belt item in hand once the map is up (screenshots).
    {
        static DONE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        if let Some(slot) = env_val!("DXVIEW_SELECT").map(str::to_owned).and_then(|v| v.parse::<usize>().ok()) {
            let n = DONE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            if n == 30 {
                injected = Some(slot);
            }
        }
    }
    if carrying.held.is_some() || crate::ragdoll::dragging() || crate::diegetic::live() {
        return; // hands are full (or on a live terminal)
    }
    // Picking up a body puts the POVCorpse "item" in hand; nothing else can be selected while carrying it.
    if let Some(body) = weapons.want_corpse.take() {
        if let Ok(ch) = children.get(*root) {
            for c in ch.iter() {
                commands.entity(c).try_despawn();
            }
        }
        weapons.held = None;
        weapons.pending = None;
        let d = assets.classes.defaults("POVCorpse");
        if let Some(stats) = weapon_stats("POVCorpse", &d) {
            let mut a = assets;
            if let Some(h) = build_held(
                stats,
                &d,
                None,
                &mut a,
                &mut images,
                &mut meshes,
                &mut materials,
                &mut commands,
                *root,
                false,
            ) {
                weapons.held = Some(h);
                weapons.corpse = Some(body);
                weapons.corpse_armed = false;
            }
        }
        return;
    }
    if let Some(body) = weapons.corpse {
        // A script took the body off the player (The Nameless Mod: AJ lays Kevo on the slab).
        if crate::carry::take_discard_body() {
            if let Ok(ch) = children.get(*root) {
                for c in ch.iter() {
                    commands.entity(c).try_despawn();
                }
            }
            commands.entity(body).try_despawn();
            weapons.corpse = None;
            weapons.held = None;
            crate::carry::set_carried_bind("");
        }
        return;
    }
    // Weapons and the usable pickups that have a first-person view (medkit, food, lockpick, binoculars...).
    let mut usable = |slot: usize| -> bool {
        // Slot 0 holds the NanoKey ring when nothing else was put there.
        if slot == 0 && inv.0.belt[0].is_none() {
            return true;
        }
        inv.0.belt[slot]
            .and_then(|i| inv.0.items.get(i))
            .map(|it| {
                it.def.kind == ItemKind::Weapon
                    || (matches!(it.def.kind, ItemKind::Pickup { .. })
                        && find(&assets.classes.defaults(&it.def.class), "PlayerViewMesh").is_some())
            })
            .unwrap_or(false)
    };
    // NextBeltItem / PrevBeltItem (MouseWheelDown / MouseWheelUp): the next usable belt slot after the one in
    // hand (or coming up), wrapping round.
    let mut injected = injected;
    if injected.is_none()
        && wheel.delta.y != 0.0
        && !crate::spawnmenu::open()
        && !crate::inventory_screen::screen_open()
        && !crate::consys::third_person()
    {
        let cur = weapons
            .pending
            .or_else(|| {
                let class = weapons.held.as_ref().map(|h| h.stats.class.clone())?;
                (0..inv.0.belt_slots()).find(|&s| {
                    inv.0.belt[s]
                        .and_then(|i| inv.0.items.get(i))
                        .is_some_and(|it| it.def.class == class)
                })
            })
            .unwrap_or(0);
        // The Nameless Mod's enlarged belt wraps at 12 (Trestkon.NextBeltItem / PrevBeltItem).
        let n = inv.0.belt_slots();
        let step = if wheel.delta.y < 0.0 { 1 } else { n - 1 };
        // Empty-handed, the start slot counts too (only the key ring in slot 0 on an empty belt: it was never
        // reached). With something in hand it doesn't (that would put it away).
        let empty_handed = weapons.held.is_none() && weapons.pending.is_none();
        let mut s = cur;
        for _ in 0..n {
            s = (s + step) % n;
            if s == cur && !empty_handed {
                break;
            }
            if usable(s) {
                injected = Some(s);
                break;
            }
            if s == cur {
                break;
            }
        }
    }
    // Slots 10 and 11 of the enlarged belt have no number key: only the wheel reaches them.
    let extra: &[(Option<KeyCode>, usize)] = if inv.0.belt_slots() > 10 { &[(None, 10), (None, 11)] } else { &[] };
    for (k, slot) in KEYS.iter().map(|(k, s)| (Some(*k), *s)).chain(extra.iter().copied()) {
        if k.is_some_and(|k| keys.just_pressed(k)) || injected == Some(slot) {
            let is_weapon = usable(slot);
            if !is_weapon {
                continue;
            }
            let w = &mut *weapons;
            match w.held.as_mut() {
                Some(h) if h.state != WState::Lowering => {
                    let same = inv.0.belt[slot]
                        .and_then(|i| inv.0.items.get(i))
                        .map(|it| it.def.class == h.stats.class)
                        .unwrap_or(slot == 0 && h.stats.class == "NanoKeyRing");
                    if same {
                        // Pressing the same slot again puts the weapon away.
                        w.pending = None;
                    } else {
                        w.pending = Some(slot);
                    }
                    h.state = WState::Lowering;
                    h.clip = Clip::named(&h.mesh, "Down", false).unwrap_or(h.clip.clone());
                    h.clip.t = 0.0;
                }
                Some(_) => w.pending = Some(slot),
                None => w.pending = Some(slot),
            }
        }
    }
    // Whatever is in hand must still be in the inventory: a stack used up from the inventory screen, an item
    // dropped or given away, or the training course's RemoveAllInventory left it in hand (a free copy). The key
    // ring and a carried body aren't inventory items.
    let gone = weapons.held.as_ref().is_some_and(|h| {
        !matches!(h.stats.class.as_str(), "NanoKeyRing" | "POVCorpse") && !inv.0.items.iter().any(|i| i.def.class == h.stats.class)
    });
    if gone {
        weapons.held = None;
        if weapons.pending_class.as_deref().is_some_and(|c| !inv.0.items.iter().any(|i| i.def.class == c)) {
            weapons.pending_class = None;
        }
    }
    // Once put away, the old view model goes (even when nothing new is coming up).
    if weapons.held.is_none() && weapons.pending.is_none() && weapons.pending_class.is_none() {
        if let Ok(ch) = children.get(*root) {
            for c in ch.iter() {
                commands.entity(c).try_despawn();
            }
        }
    }
    // Setting SmartBinoculars: the scope key with empty hands takes
    // out the binoculars.
    if weapons.held.is_none()
        && weapons.pending.is_none()
        && (keys.just_pressed(KeyCode::BracketLeft) || keys.just_pressed(KeyCode::KeyZ))
        && setting!("SmartBinoculars") > 0.5
        && inv.0.items.iter().any(|i| i.def.class == "Binoculars")
    {
        weapons.pending_class = Some("Binoculars".into());
    }
    // The Nameless Mod's fists (trestkon.rs): a new glove builds them again; a left click once the hands have been
    // empty a moment raises them (Trestkon.ParseLeftClick), not in the platformer.
    if crate::trestkon::active() {
        let fists_held = weapons.held.as_ref().is_some_and(|h| h.stats.class.eq_ignore_ascii_case("WeaponFists"));
        if crate::trestkon::take_rebuild() && fists_held {
            weapons.held = None;
            weapons.pending_class = Some("WeaponFists".into());
        }
        let empty = weapons.held.is_none()
            && weapons.pending.is_none()
            && weapons.pending_class.is_none()
            && weapons.corpse.is_none()
            && carrying.held.is_none();
        let ready = crate::trestkon::note_hands(empty, time.delta_secs());
        if empty
            && ready
            && mouse.just_pressed(MouseButton::Left)
            && !crate::keybinds::UI_MODE.load(std::sync::atomic::Ordering::Relaxed)
            && !crate::radish::active()
            // (Not in a cut scene or a conversation, nor on the intro map: a tap to move a phone's intro on raised
            // the fists over it.)
            && !crate::cinematic::active()
            && !crate::consys::third_person()
            && !crate::menus::intro_map()
            && !crate::tnmmode::on_intro_map()
            && inv.0.items.iter().any(|i| i.def.class.eq_ignore_ascii_case("WeaponFists"))
        {
            weapons.pending_class = Some("WeaponFists".into());
        }
    }
    // Raise the pending weapon once nothing is held.
    if weapons.held.is_none() {
        let want: Option<String> = match weapons.pending.take() {
            Some(0) if inv.0.belt[0].is_none() => Some("NanoKeyRing".to_string()),
            Some(slot) => inv.0.belt[slot]
                .and_then(|i| inv.0.items.get(i))
                .map(|i| i.def.class.clone()),
            None => weapons
                .pending_class
                .take()
                .and_then(|c| inv.0.items.iter().find(|i| i.def.class == c))
                .map(|i| i.def.class.clone()),
        };
        if let Some(class) = want {
            let d = assets.classes.defaults(&class);
            if let Some(mut stats) = weapon_stats(&class, &d) {
                if !stats.item && stats.class != "POVCorpse" {
                    weapons.last_weapon = Some(stats.clone());
                }
                if let Some(m) = weapons.mods.get(&class) {
                    apply_mods(&mut stats, m);
                }
                if crate::legendary::on() {
                    crate::legendary::acquire(&mut assets.classes, &class, crate::legendary::mission(), None);
                    crate::legendary::apply_stats(&mut stats, crate::legendary::mask_of(&class), false);
                }
                // A weapon brought back (from another map or a save) fires the ammo it had loaded.
                // uc: DeusExWeapon.TravelPostAccept
                if let Some(a) = weapons.loaded_ammo.get(&class) {
                    let reload_mod = weapons.mods.get(&class).map_or(0.0, |m| m.reload);
                    let speed_of = |p: &str| Some(fp(&assets.classes.defaults(p), "Speed", 0.0)).filter(|v| *v > 0.0);
                    stats.load_ammo(&a.clone(), reload_mod, speed_of);
                }
                if let Ok(ch) = children.get(*root) {
                    for c in ch.iter() {
                        commands.entity(c).try_despawn();
                    }
                }
                let mut a = assets;
                let loaded = clips.0.get(&class).copied();
                if let Some(h) = build_held(
                    stats,
                    &d,
                    loaded,
                    &mut a,
                    &mut images,
                    &mut meshes,
                    &mut materials,
                    &mut commands,
                    *root,
                    false,
                ) {
                    clips.0.entry(class).or_insert(h.stats.reload_count);
                    crate::hudfade::note();
                    weapons.held = Some(h);
                }
            }
        }
    }
}

/// Put the item in hand away (PutInHand(None)): it lowers and nothing comes up after it.
/// Putting the weapon away (DownWeapon: the scope off, its Down animation, then nothing in hand).
/// uc: DeusExWeapon.DownWeapon:Begin
pub fn put_away(w: &mut Weapons) {
    if let Some(h) = w.held.as_mut() {
        if h.state != WState::Lowering {
            w.pending = None;
            h.state = WState::Lowering;
            h.clip = Clip::named(&h.mesh, "Down", false).unwrap_or(h.clip.clone());
            h.clip.t = 0.0;
        }
    }
}
