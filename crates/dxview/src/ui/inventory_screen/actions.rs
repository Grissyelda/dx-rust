//! Moving, using, combining and dropping items.

use super::*;

/// The chosen button's action when it's enabled (Exit, nav, Equip, Use, Drop, Sort, Pack, Change Ammo).
/// False = the screen closed (nothing more this frame).
pub(super) fn run_action(cx: &mut InvCx, action: Option<Btn>, sel_class: &Option<String>) -> bool {
    if let Some(b) = action {
        if btn_enabled(b, cx.st, &mut cx.assets, &cx.inv.0) {
            crate::sound::play_player("DeusExSounds.UserInterface.Menu_Press", 0.25, 0.0);
            match b {
                Btn::Exit => {
                    close_screen(cx);
                    return false;
                }
                Btn::Nav(i) => {
                    cx.st.screen = i;
                    cx.st.persona = Default::default();
                }
                Btn::NavArrow(k) => nav_scroll(if k == 0 { -1 } else { 1 }),
                Btn::Equip => {
                    if let Some(c) = sel_class.clone() {
                        equip(cx.st, class_of(&c), &mut cx.weapons);
                    }
                }
                Btn::Use => {
                    if let Some(c) = sel_class.clone() {
                        cx.weapons.use_request = Some(class_of(&c).to_string());
                    }
                }
                Btn::Drop => {
                    let InvCx { st, binds, inv, weapons, assets, player, cam, drops, msg, .. } = cx;
                    // Setting DropStacks: Shift + Drop drops the whole stack.
                    DROP_STACK.store(
                        setting!("DropStacks") > 0.5
                            && (binds.keys.pressed(KeyCode::ShiftLeft) || binds.keys.pressed(KeyCode::ShiftRight))
                                != (setting!("their:iDropStacks") > 1.5),
                        std::sync::atomic::Ordering::Relaxed,
                    );
                    if let Some(c) = sel_class.clone() {
                        drop_item(
                            st,
                            &c,
                            inv,
                            weapons,
                            assets,
                            player,
                            cam,
                            drops,
                            msg,
                            false,
                        );
                    }
                }
                Btn::Second => {
                    if let Some(c) = sel_class.clone() {
                        let name = str_p(&cx.assets.classes.defaults(class_of(&c)), "ItemName");
                        cx.st.set_status(crate::second::assign(class_of(&c), &name));
                    }
                }
                Btn::Sort => cx.inv.0.auto_sort(),
                Btn::Pack => {
                    if !cx.inv.0.pack() {
                        cx.st.set_status("Already packed".into());
                    }
                }
                Btn::ChangeAmmo => {
                    let InvCx { st, inv, weapons, clips, assets, .. } = cx;
                    if let Some(c) = sel_class.clone() {
                        load_ammo(
                            st,
                            class_of(&c),
                            None,
                            inv,
                            weapons,
                            clips,
                            assets,
                        );
                    }
                }
            }
        }
    }
    true
}

pub(super) fn select(st: &mut InvScreen, sel: Sel, inv: &PlayerInventory) {
    if st.sel.as_ref() != Some(&sel) {
        crate::sound::play_player("DeusExSounds.UserInterface.Menu_Press", 0.25, 0.0);
        st.scroll = 0;
    }
    st.belt_sel = match &sel {
        Sel::Item(c) => inv
            .0
            .items
            .iter()
            .position(|i| &i.key() == c)
            .and_then(|i| inv.0.belt_pos(i)),
        _ => None,
    };
    st.sel = Some(sel);
}

/// Whether the dragged thing can go where the mouse is (UpdateDragMouse).
pub(super) fn drag_valid(
    d: &Drag,
    hit: &Hit,
    mouse: (i32, i32),
    view: &View,
    assets: &mut RuntimeAssets,
) -> bool {
    match &d.src {
        DragSrc::Item(c) => match hit {
            Hit::Belt(slot) => *slot != 0,
            Hit::Item(t) if class_of(c) == "BioelectricCell" && t != c => view.item(t).is_some_and(|(_, it)| crate::gear::takes_cell(it, &assets.classes.defaults(class_of(t)))),
            Hit::Item(t) if t == c => grid_target(c, mouse, view, d.rot).is_some(),
            Hit::Item(t) => c.starts_with("WeaponMod") && weapon_for_mod(c, t, view, assets),
            Hit::Grid(..) => grid_target(c, mouse, view, d.rot).is_some(),
            _ => false,
        },
        DragSrc::Belt(_) => matches!(hit, Hit::Belt(s) if *s != 0),
    }
}

pub(super) fn weapon_for_mod(mod_key: &str, weapon_key: &str, view: &View, assets: &mut RuntimeAssets) -> bool {
    let Some((_, it)) = view.item(weapon_key) else {
        return false;
    };
    if it.def.kind != ItemKind::Weapon {
        return false;
    }
    let (mod_class, weapon) = (class_of(mod_key), class_of(weapon_key));
    let d = assets.classes.defaults(weapon);
    weapon_stats(weapon, &d).is_some_and(|w| mod_fits(mod_class, &w, view.weapons.mods.get(weapon)))
}

/// CalculateItemPosition: the grid cell the dragged item would go to (centred on the icon), if empty.
pub(super) fn grid_target(class: &str, mouse: (i32, i32), view: &View, rot: bool) -> Option<(u32, u32)> {
    let (idx, it) = view.item(class)?;
    let (mut iw, mut ih) = (it.def.large_size.0 as i32, it.def.large_size.1 as i32);
    let mut size = it.def.inv_size;
    if rot {
        (iw, ih) = (ih, iw);
        size = (size.1, size.0);
    }
    let ax = if iw > INV_BUTTON {
        iw / 2 - INV_BUTTON / 2
    } else {
        0
    };
    let ay = if iw > INV_BUTTON {
        ih / 2 - INV_BUTTON / 2
    } else {
        0
    };
    let px = mouse.0 - ITEMS.0 - ax;
    let py = mouse.1 - ITEMS.1 - ay;
    if px > INV_BUTTON * INV_COLS as i32 || py > INV_BUTTON * INV_ROWS as i32 {
        return None;
    }
    let (sx, sy) = (
        (px / INV_BUTTON).max(0) as u32,
        (py / INV_BUTTON).max(0) as u32,
    );
    view.inv.fits(size, sx, sy, Some(idx)).then_some((sx, sy))
}

#[allow(clippy::too_many_arguments)]
pub(super) fn finish_drag(
    st: &mut InvScreen,
    d: &Drag,
    hit: &Hit,
    mouse: (i32, i32),
    inv: &mut PlayerInventory,
    weapons: &mut Weapons,
    assets: &mut RuntimeAssets,
) {
    match &d.src {
        DragSrc::Item(c) => {
            let Some(idx) = inv.0.items.iter().position(|i| &i.key() == c) else {
                return;
            };
            match hit {
                Hit::Belt(slot) if *slot != 0 || setting!("their:iSmartKeyring") > 0.5 => {
                    inv.0.belt_assign(idx, *slot);
                    st.belt_sel = Some(*slot);
                }
                Hit::Item(t) if t != c && c.starts_with("WeaponMod") => {
                    let tc = class_of(t);
                    let d = assets.classes.defaults(tc);
                    let Some(w) = weapon_stats(tc, &d) else { return };
                    let stt = weapons.mods.entry(tc.to_string()).or_default();
                    if fit_mod(class_of(c), &w, stt) {
                        // WeaponMod.ApplyMod, then the mod is gone.
                        inv.0.remove(idx);
                        st.set_status(format!("{} upgraded", w.name));
                        st.sel = Some(Sel::Item(t.clone()));
                        // A drawn weapon picks up its new stats next time it's raised.
                    }
                }
                // A biocell on worn gear charges it (gear.rs).
                Hit::Item(t) if t != c && class_of(c) == "BioelectricCell" && crate::gear::kind(class_of(t), &assets.classes.defaults(class_of(t))).is_some() => {
                    let d = assets.classes.defaults(class_of(t));
                    if let Some(m) = crate::gear::recharge(&mut inv.0, t, &d) {
                        st.set_status(m);
                        st.sel = Some(Sel::Item(t.clone()));
                    }
                }
                // The Nameless Mod: chemicals dropped on a wine bottle (or the bottle on the chemicals) make a Molotov
                // (tnmPersonaScreenInventory's drag craft).
                Hit::Item(t) if t != c && crate::trestkon::molotov_pair(&inv.0, class_of(c), class_of(t)).is_some() => {
                    let chem = crate::trestkon::molotov_pair(&inv.0, class_of(c), class_of(t)).unwrap_or_default();
                    let msg = crate::trestkon::craft_molotov(&mut inv.0, &mut assets.classes, &chem);
                    if !msg.is_empty() {
                        st.set_status(msg);
                    }
                    st.sel = None;
                    return;
                }
                Hit::Item(_) | Hit::Grid(..) => {
                    let view = View {
                        inv: &inv.0,
                        weapons,
                        clips: &Clips::default(),
                        charged: &crate::charged::ActiveCharged::default(),
                    };
                    if let Some((x, y)) = grid_target(c, mouse, &view, d.rot) {
                        inv.0.move_item_turned(idx, x, y, d.rot);
                    }
                }
                _ => {}
            }
            st.sel = st.sel.clone().or(Some(Sel::Item(c.clone())));
        }
        DragSrc::Belt(from) => match hit {
            Hit::Belt(to) if *to != 0 => {
                inv.0.belt_swap(*from, *to);
                st.belt_sel = Some(*to);
            }
            Hit::Belt(_) => {}
            _ => {
                // Dragged off the belt: ClearSlotItem.
                if *from != 0 {
                    inv.0.belt[*from] = None;
                    st.belt_sel = None;
                }
            }
        },
    }
}

/// EquipSelectedItem: PutInHand, or put it away if it's already in hand.
pub(super) fn equip(st: &mut InvScreen, class: &str, weapons: &mut Weapons) {
    let in_hand = weapons
        .held
        .as_ref()
        .is_some_and(|h| h.stats.class == class && h.state != WState::Lowering)
        || weapons.pending_class.as_deref() == Some(class);
    weapons.pending = None;
    if in_hand {
        weapons.pending_class = None;
    } else {
        weapons.pending_class = Some(class.to_string());
    }
    if let Some(h) = weapons.held.as_mut() {
        if h.state != WState::Lowering {
            h.state = WState::Lowering;
            h.clip = crate::weapons::Clip::named(&h.mesh, "Down", false).unwrap_or(h.clip.clone());
            h.clip.t = 0.0;
        }
    }
    let _ = st;
}

/// PersonaScreenInventory.DropSelectedItem / DeusExPlayer.DropItem(item, bDrop=True).
#[allow(clippy::too_many_arguments)]
/// The next drop takes the whole stack (Shift + Drop, setting DropStacks).
pub(super) static DROP_STACK: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub(super) fn drop_item(
    st: &mut InvScreen,
    class: &str,
    inv: &mut PlayerInventory,
    weapons: &mut Weapons,
    assets: &mut RuntimeAssets,
    player: &Player,
    cam: &Transform,
    throws: &mut crate::destruct::ItemThrows,
    msg: &mut crate::movers::HudMessage,
    // DropItem(bDrop = False): thrown from the hand along the view; the inventory screen's Drop lets it fall.
    throw: bool,
) {
    let key = class;
    let Some(idx) = inv.0.items.iter().position(|i| i.key() == key) else {
        return;
    };
    let class = class_of(key);
    // "don't let us throw away the nanokeyring"
    if class == "NanoKeyRing" || class == "POVCorpse" {
        return;
    }
    let d = assets.classes.defaults(class);
    let name = str_p(&d, "ItemName");
    // A canister keeps what it holds when it leaves the inventory.
    let mut extra: Vec<Property> = crate::augcan::contents(inv, key)
        .map(|augs| {
            augs.iter()
                .enumerate()
                .map(|(k, a)| Property {
                    name: "AddAugs".into(),
                    index: k as u32,
                    value: Value::Name(if a.is_empty() { "None".into() } else { a.clone() }),
                })
                .collect()
        })
        .unwrap_or_default();
    // Weapons only drop when idle; active charged pickups can't be dropped.
    let held = weapons
        .held
        .as_ref()
        .is_some_and(|h| h.stats.class == class);
    if held
        && weapons.held.as_ref().is_some_and(|h| {
            !matches!(h.state, WState::Idle | WState::Lowering | WState::Reloading)
        })
    {
        st.set_status(format!("{name} cannot be dropped here"));
        return;
    }
    // Where it leaves the hand: in front of the eyes (Location + 0.8 x CollisionRadius along the view).
    let f = cam.forward().as_vec3();
    let fw = DVec3::new(f.x as f64, f.z as f64, 0.0).normalize_or_zero();
    let at = player.body.location
        + fw * (0.8 * player.params.radius)
        + DVec3::new(0.0, 0.0, player.eye_height);
    let grenade = matches!(
        class,
        "WeaponLAM" | "WeaponGasGrenade" | "WeaponEMPGrenade" | "WeaponNanoVirusGrenade"
    );
    let mut pickup_ammo = Some(0);
    if inv.0.items[idx].def.kind == ItemKind::Weapon {
        // Framing (framing.rs): the weapon stays registered to whoever it belongs to.
        extra.extend(crate::framing::drop_props(class));
        if grenade {
            // Grenades take all their ammo with them (the TestBox hack in Weapon.DropFrom).
            if let Some(a) = class_p(&d, "AmmoName") {
                if let Some(p) = inv.0.ammo.iter().position(|x| x.0 == a) {
                    pickup_ammo = Some(inv.0.ammo[p].1 as i32);
                    inv.0.ammo.remove(p);
                }
            }
        }
        if held {
            weapons.held = None;
            weapons.pending = None;
        }
        if weapons.pending_class.as_deref() == Some(class) {
            weapons.pending_class = None;
        }
    } else {
        pickup_ammo = None;
    }
    extra.extend(crate::gear::dropped(&mut inv.0.items[idx], &d));
    let left_before = inv.0.items[idx].count;
    let whole = DROP_STACK.swap(false, std::sync::atomic::Ordering::Relaxed)
        && left_before > 1
        && matches!(inv.0.items[idx].def.kind, ItemKind::Pickup { .. });
    if whole {
        // One pickup carrying the stack (NumCopies), as DeusExPickup drops a stack.
        let n = left_before;
        for _ in 1..n {
            inv.0.drop_one(idx);
        }
        extra.push(Property { name: "NumCopies".into(), index: 0, value: Value::Int(n as i32) });
    }
    let left_before = if whole { 1 } else { left_before };
    if inv.0.drop_one(idx).is_none() {
        return;
    }
    if left_before <= 1 {
        st.sel = None;
        st.belt_sel = None;
        if held {
            weapons.held = None;
        }
    }
    let mut seed = (at.x * 13.0 + at.y * 7.0) as u64 | 1;
    let mut rnd = || {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((seed >> 33) as f64 / (1u64 << 31) as f64) * 2.0 - 1.0
    };
    let vel = if throw {
        // Vector(ViewRotation) x AugMuscle x 300 + 220 up + 40 x VRand.
        let v = DVec3::new(f.x as f64, f.z as f64, f.y as f64).normalize_or_zero();
        let mult = crate::abilities::aug_level("AugMuscle").map_or(1.0, |l| 1.25 + 0.25 * l as f64);
        v * mult * 300.0 + DVec3::new(0.0, 0.0, 220.0) + DVec3::new(rnd(), rnd(), rnd()).normalize_or_zero() * 40.0
    } else {
        DVec3::new(rnd(), rnd(), rnd()).normalize_or_zero() * 30.0
    };
    throws.0.push((class.to_string(), at, vel, pickup_ammo, extra));
    crate::sound::play_player("DeusExSounds.Generic.Pickup", 0.0, 0.0);
    st.set_status(format!("{name} dropped"));
    let _ = msg;
}

/// WeaponChangeAmmo / LoadAmmo: `want` None cycles to the next ammo type we have rounds of.
pub(super) fn load_ammo(
    st: &mut InvScreen,
    class: &str,
    want: Option<String>,
    inv: &mut PlayerInventory,
    weapons: &mut Weapons,
    clips: &mut Clips,
    assets: &mut RuntimeAssets,
) {
    let d = assets.classes.defaults(class);
    let names = ammo_names(&d);
    if names.len() < 2 {
        return;
    }
    let cur = weapons
        .loaded_ammo
        .get(class)
        .cloned()
        .or_else(|| class_p(&d, "AmmoName"))
        .unwrap_or_default();
    let next = match want {
        Some(a) => Some(a).filter(|a| *a != cur && inv.0.ammo.iter().any(|x| &x.0 == a && x.1 > 0)),
        None => {
            let i = names.iter().position(|n| *n == cur).unwrap_or(0);
            (1..names.len())
                .map(|k| names[(i + k) % names.len()].clone())
                .find(|n| inv.0.ammo.iter().any(|x| &x.0 == n && x.1 > 0))
        }
    };
    let Some(n) = next else { return };
    // The rounds in the clip go back into their box; the weapon reloads with the new type when next fired.
    let loaded = clips.0.get(class).copied().unwrap_or(0);
    if loaded > 0 {
        match inv.0.ammo.iter_mut().find(|x| x.0 == cur) {
            Some(e) => e.1 += loaded,
            None => inv.0.ammo.push((cur.clone(), loaded)),
        }
    }
    clips.0.insert(class.to_string(), 0);
    weapons.loaded_ammo.insert(class.to_string(), n.clone());
    if let Some(h) = weapons.held.as_mut().filter(|h| h.stats.class == class) {
        h.stats.ammo_class = Some(n.clone());
    }
    let an = crate::pickups::display_name(&mut assets.classes, &n);
    st.set_status(format!("{an} loaded"));
}
