//! The ammo display and the object belt.

use super::*;

/// HUDAmmoDisplay.
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_ammo(
    hud: &mut ClassicHud,
    assets: &mut RuntimeAssets,
    c: &mut Canvas,
    font: Option<&UiFont>,
    snap: &Snapshot,
    inv: &PlayerInventory,
) {
    let Some(h) = snap.held.as_ref() else { return };
    if let Some(t) = hud.ui(assets, "HUDAmmoDisplayBackground_1") {
        c.texture(13, 13, 80, 54, 0, 0, &t, crate::menuui::bg_style(), crate::menuui::h_col(0));
    }
    if let Some(f) = font {
        c.text(
            f,
            66,
            17,
            21,
            8,
            HAlign::Center,
            VAlign::Top,
            crate::menuui::h_col(8),
            "AMMO",
        );
        c.text(
            f,
            66,
            48,
            21,
            8,
            HAlign::Center,
            VAlign::Top,
            crate::menuui::h_col(8),
            // Setting AmmoTotal: the rounds left instead of the clips.
            if setting!("AmmoTotal") > 0.5 {
                "TOTAL"
            } else if crate::overhaul::active() && setting!("their:bDisplayClips") < 0.5 {
                "MAGS"
            } else {
                "CLIPS"
            },
        );
    }
    if let Some(t) = hud.ui(assets, "HUDAmmoDisplayBorder_1") {
        c.texture(0, 0, 95, 77, 0, 0, &t, crate::menuui::border_style(), crate::menuui::border_col());
    }
    let class = h.class.clone();
    if let Some(icon) = hud
        .path_default(assets, &class, "Icon")
        .and_then(|p| hud.tex(assets, &p))
    {
        c.texture(22, 20, 40, 35, 0, 0, &icon, Style::Masked, [255, 255, 255]);
    }
    let Some(f) = font else { return };
    let low_mark = match find(hud.defaults(assets, &class), "LowAmmoWaterMark") {
        Some(Value::Int(n)) => *n,
        Some(Value::Byte(n)) => *n as i32,
        _ => 0,
    };
    let loaded = h.loaded;
    let pool = h.ammo_class.as_ref().map(|a| {
        inv.0
            .ammo
            .iter()
            .find(|x| &x.0 == a)
            .map(|x| x.1)
            .unwrap_or(0) as i32
    });
    let has_ammo_type = pool.is_some();
    // AmmoType.AmmoAmount counts the rounds in the gun too.
    let amount = if has_ammo_type {
        pool.unwrap_or(0) + if h.reload_count > 0 { loaded } else { 0 }
    } else {
        0
    };
    let reload = h.reload_count as i32;
    let reloading = h.reloading;
    // Setting AmmoMaxCyan: cyan when you carry all you can of it.
    let max_ammo = h
        .ammo_class
        .clone()
        .map_or(i32::MAX, |a| crate::ammo::most(assets, &a).min(i32::MAX as u32) as i32);
    let full = setting!("AmmoMaxCyan") > 0.5 && has_ammo_type && amount >= max_ammo;
    let col = if full {
        [0, 255, 255]
    } else if amount < low_mark {
        COL_AMMO_LOW
    } else {
        COL_AMMO
    };
    let (in_clip, clips_real) = ammo_counts(reload, has_ammo_type, amount, loaded);
    let clips_left = if setting!("AmmoTotal") > 0.5 && has_ammo_type {
        (amount - in_clip).max(0)
    } else {
        clips_real
    };
    let info_x = 66;
    // The Nameless Mod's Moonlight Blade with its bolts on shows the bio cells it throws them with (none is "N/A"),
    // and N/A for clips; with them off it reads like any blade.
    // uc: TNMHUDAmmoDisplay.DrawWindow
    if crate::tnmmode::active() && class.eq_ignore_ascii_case("WeaponMoonlightBlade") && crate::tnmweapon::moonlight_alt() {
        let cells: u32 = inv.0.items.iter().filter(|x| x.def.class == "BioelectricCell").map(|x| x.count).sum();
        let top = if cells > 0 { cells.to_string() } else { "N/A".to_string() };
        c.text(f, info_x, 26, 20, 9, HAlign::Center, VAlign::Center, col, &top);
        c.text(f, info_x, 38, 20, 9, HAlign::Center, VAlign::Center, col, "N/A");
    } else if reload > 1 {
        let t = if reloading {
            "---".to_string()
        } else {
            in_clip.to_string()
        };
        c.text(
            f,
            info_x,
            26,
            20,
            9,
            HAlign::Center,
            VAlign::Center,
            col,
            &t,
        );
        let ccol = if full {
            [0, 255, 255]
        } else if clips_real == 0 || (clips_real == 1 && amount < 2 * reload) {
            COL_AMMO_LOW
        } else {
            COL_AMMO
        };
        let t = if reloading {
            "---".to_string()
        } else {
            clips_left.to_string()
        };
        c.text(
            f,
            info_x,
            38,
            20,
            9,
            HAlign::Center,
            VAlign::Center,
            ccol,
            &t,
        );
    } else {
        c.text(
            f,
            info_x,
            38,
            20,
            9,
            HAlign::Center,
            VAlign::Center,
            col,
            "N/A",
        );
        let t = if reload == 0 {
            "N/A".to_string()
        } else if reloading {
            "---".to_string()
        } else {
            amount.to_string()
        };
        c.text(
            f,
            info_x,
            26,
            20,
            9,
            HAlign::Center,
            VAlign::Center,
            col,
            &t,
        );
    }
    if h.can_track {
        c.text(
            f,
            25,
            56,
            65,
            8,
            HAlign::Center,
            VAlign::Center,
            snap.lock_color,
            &snap.lock_text,
        );
    } else if setting!("their:bShowAmmoTypeInAmmoHUD") > 0.5 && h.reload_count > 0 {
        // What is loaded.
        if let Some(a) = h.ammo_class.clone() {
            let name = hud.str_default(assets, &a, "beltDescription").unwrap_or_default();
            let tint = ammo_tint(hud, assets, &a).unwrap_or(COL_AMMO);
            c.text(f, 25, 56, 65, 8, HAlign::Center, VAlign::Center, tint, &name);
        }
    }
    if setting!("their:bDrawAddonsOnAmmoDisplay") > 0.5 {
        if let Some(m) = snap.mods.get(&class) {
            let on = [(m.laser, "L"), (m.scope, "S"), (m.silencer, "Q")];
            for (i, (_, t)) in on.iter().filter(|o| o.0).enumerate() {
                c.text(f, 16, 47 - 7 * i as i32, 8, 8, HAlign::Left, VAlign::Top, COL_AMMO, t);
            }
        }
    }
}

/// The colour an overhaul gives a kind of ammo, while its kinds are told apart by colour.
fn ammo_tint(hud: &mut ClassicHud, assets: &mut RuntimeAssets, ammo: &str) -> Option<Rgb> {
    if setting!("their:bColorCodedAmmo") < 0.5 {
        return None;
    }
    match find(hud.defaults(assets, ammo), "ammoHUDColor") {
        Some(Value::Struct(_, b)) if b.len() >= 3 && b[..3] != [0, 0, 0] => Some([b[0], b[1], b[2]]),
        _ => None,
    }
}

/// The long belt's own border pictures, from left to right: where, how wide, which.
pub(crate) fn long_border(assets: &mut RuntimeAssets) -> Vec<(i32, i32, String)> {
    let path = |v: &Value| if let Value::Path(p) = v { Some(p.clone()) } else { None };
    let d = assets.classes.defaults(if crate::tnmmode::active() { "tnmHUDObjectBelt" } else { "HUDObjectBelt" });
    if !crate::tnmmode::active() {
        let big = find(&d, "texBorderBig").and_then(path);
        let ui = |n: &str| format!("DeusExUI.UserInterface.HUDObjectBeltBorder_{n}");
        return [Some((0, 256, ui("1"))), big.map(|b| (256, 512, b)), Some((612, 29, ui("3")))].into_iter().flatten().collect();
    }
    [(0, 256), (256, 256), (512, 133)]
        .into_iter()
        .enumerate()
        .filter_map(|(i, (x, w))| d.iter().find(|p| p.name.eq_ignore_ascii_case("ExtraTexBorder") && p.index as usize == i).and_then(|p| path(&p.value)).map(|p| (x, w, p)))
        .collect()
}

// uc: DeusExWeapon.AmmoLeftInClip
// uc: DeusExWeapon.NumClips
/// DeusExWeapon.AmmoLeftInClip and NumClips.
pub(super) fn ammo_counts(reload: i32, has_ammo_type: bool, amount: i32, loaded: i32) -> (i32, i32) {
    let in_clip = if reload == 0 {
        1
    } else if !has_ammo_type || amount == 0 {
        0
    } else {
        loaded.min(amount)
    };
    let clips = if reload == 0 || !has_ammo_type || amount == 0 {
        0
    } else {
        ((amount - in_clip) + (reload - 1)) / reload
    };
    (in_clip, clips)
}

/// Belt slot x positions (UI units inside the belt window): 1..9 left to right, then the key ring slot 0.
pub(super) fn slot_rect(slot: usize, slots: usize) -> (i32, i32, i32) {
    if slot == 0 {
        (10 + (slots as i32 - 1) * 51, 6, 44)
    } else {
        (10 + (slot as i32 - 1) * 51, 6, 51)
    }
}

/// HUDObjectBelt + HUDObjectSlot.
pub(super) fn draw_belt(
    hud: &mut ClassicHud,
    assets: &mut RuntimeAssets,
    c: &mut Canvas,
    font: Option<&UiFont>,
    snap: &Snapshot,
    inv: &PlayerInventory,
) {
    if let Some(t) = hud.ui(assets, "HUDObjectBeltBackground_Left") {
        c.texture(2, 6, 9, 54, 0, 0, &t, crate::menuui::bg_style(), crate::menuui::h_col(0));
    }
    // The Nameless Mod's Enlarged Belt: 12 slots, the right end at 616 and its own border art (ExtraTexBorder).
    // uc: tnmHUDObjectBelt.DrawBackground, tnmHUDObjectBelt.DrawBorder, tnmHUDObjectBelt.CreateSlots
    let slots = inv.0.belt_slots();
    let big = slots > 10;
    if let Some(t) = hud.ui(assets, "HUDObjectBeltBackground_Right") {
        c.texture(if big { 616 } else { 514 }, 6, 8, 54, 0, 0, &t, crate::menuui::bg_style(), crate::menuui::h_col(0));
    }
    if big {
        for (x, w, path) in long_border(assets) {
            if let Some(t) = hud.tex(assets, &path) {
                c.texture(x, 0, w, 69, 0, 0, &t, crate::menuui::border_style(), crate::menuui::border_col());
            }
        }
    } else {
        for (name, x, w) in [
            ("HUDObjectBeltBorder_1", 0, 256),
            ("HUDObjectBeltBorder_2", 256, 256),
            ("HUDObjectBeltBorder_3", 512, 29),
        ] {
            if let Some(t) = hud.ui(assets, name) {
                c.texture(x, 0, w, 69, 0, 0, &t, crate::menuui::border_style(), crate::menuui::border_col());
            }
        }
    }
    let cell = hud.ui(assets, "HUDObjectBeltBackground_Cell");
    let borders: [Option<Arc<UiTex>>; 9] = [
        "TL", "TR", "BL", "BR", "Left", "Right", "Top", "Bottom", "Center",
    ]
    .map(|n| hud.ui(assets, &format!("PersonaItemHighlight_{n}")));
    let held_class = snap.held.as_ref().map(|h| h.class.clone());
    // 3D HUD: the item in hand is a model over its slot (hud3d.rs).
    let model = crate::hud3d::held();
    hud.slot_texts.clear();
    for slot in 0..slots {
        let (sx, sy, sw) = slot_rect(slot, slots);
        let sh = 54;
        // DrawHUDBackground.
        if let Some(t) = &cell {
            c.texture(sx, sy, sw, sh, 0, 0, t, crate::menuui::bg_style(), crate::menuui::h_col(0));
        }
        // What's in the slot: belt entries, or the nano key ring in slot 0.
        let item = inv.0.belt[slot].and_then(|i| inv.0.items.get(i));
        let (class, desc, icon_path, text) = match item {
            Some(it) => {
                let text = slot_text(hud, assets, it, snap, inv);
                (
                    Some(it.def.class.clone()),
                    belt_name(it, snap.mods.contains_key(&it.def.class)),
                    it.def.icon.clone(),
                    text,
                )
            }
            None if slot == 0 => (
                Some("NanoKeyRing".to_string()),
                hud.str_default(assets, "NanoKeyRing", "beltDescription")
                    .unwrap_or_else(|| "KEY RING".into()),
                hud.path_default(assets, "NanoKeyRing", "Icon"),
                String::new(),
            ),
            None => (None, String::new(), None, String::new()),
        };
        // (An overhaul's kinds of ammo by colour.)
        let loaded = class.as_ref().filter(|_| !text.is_empty() && crate::overhaul::active()).and_then(|c| {
            snap.loaded_ammo.get(c).cloned().or_else(|| match find(hud.defaults(assets, c), "AmmoName") {
                Some(Value::Path(p)) => p.rsplit('.').next().map(str::to_string),
                _ => None,
            })
        });
        let tint = loaded.and_then(|a| ammo_tint(hud, assets, &a));
        hud.slot_texts.push(text.clone());
        let selected = class.is_some() && class == held_class;
        let pending = snap.pending == Some(slot);
        // fillMode FM_Selected: a translucent box under the icon.
        if selected {
            c.fill(
                sx + 1,
                sy + 3,
                42,
                37,
                Style::Translucent,
                COL_SLOT_SELECTED,
            );
        }
        if let Some(icon) = icon_path.and_then(|p| hud.tex(assets, &p)) {
            if model.is_none() || item.is_none() || model != class {
                c.texture(sx + 1, sy + 3, 42, 37, 0, 0, &icon, Style::Masked, [255, 255, 255]);
            }
            if let Some(f) = font {
                // tnmHUDObjectSlot.DrawWindow: a Legendary weapon's label in its attributes' colour, 1 unit right.
                // uc: tnmHUDObjectSlot.DrawWindow
                let (lx, lcol) = match class.as_deref().filter(|_| crate::tnmmode::active()) {
                    Some(cl) => (sx + 2, crate::legendary::attribute_color(crate::legendary::mask_of(cl)).unwrap_or(COL_SLOT_TEXT)),
                    None => (sx + 1, COL_SLOT_TEXT),
                };
                c.text(f, lx, sy + 42, 42, 7, HAlign::Center, VAlign::Center, lcol, &desc);
                if !text.is_empty() {
                    c.text(
                        f,
                        sx + 1,
                        sy + 32,
                        42,
                        8,
                        HAlign::Center,
                        VAlign::Center,
                        tint.unwrap_or(COL_SLOT_TEXT),
                        &text,
                    );
                }
            }
            if selected || pending {
                c.borders(
                    sx,
                    sy + 2,
                    44,
                    50,
                    &borders,
                    Style::Masked,
                    COL_SELECTION_BORDER,
                );
            }
        }
        if let Some(f) = font {
            c.text(
                f,
                sx + 37,
                sy + 3,
                6,
                7,
                HAlign::Right,
                VAlign::Center,
                COL_SLOT_TEXT,
                &match slot {
                    10 if !crate::tnmmode::active() => "-".to_string(),
                    11 if !crate::tnmmode::active() => "=".to_string(),
                    n => n.to_string(),
                },
            );
        }
    }
}

/// A name on the belt, marked when the weapon has mods on it.
pub(crate) fn belt_name(it: &imsim_core::inventory::Item, modded: bool) -> String {
    if modded && setting!("their:bBeltShowModified") > 0.5 { format!("{}+", it.def.belt_name) } else { it.def.belt_name.clone() }
}

/// HUDObjectSlot.UpdateItemText.
pub(super) fn slot_text(
    hud: &mut ClassicHud,
    assets: &mut RuntimeAssets,
    it: &imsim_core::inventory::Item,
    snap: &Snapshot,
    inv: &PlayerInventory,
) -> String {
    let class = it.def.class.clone();
    match it.def.kind {
        ItemKind::Weapon => {
            let d = hud.defaults(assets, &class).to_vec();
            let ammo_name = match find(&d, "AmmoName") {
                Some(Value::Path(p)) => p.rsplit('.').next().unwrap_or("").to_string(),
                _ => "AmmoNone".into(),
            };
            let h2h = matches!(find(&d, "bHandToHand"), Some(Value::Bool(true)));
            let reload = match find(&d, "ReloadCount") {
                Some(Value::Int(n)) => *n,
                Some(Value::Byte(n)) => *n as i32,
                _ => 0,
            };
            let mut text = String::new();
            if ammo_name != "AmmoNone" && !ammo_name.is_empty() && !h2h && reload != 0 {
                let current = snap
                    .loaded_ammo
                    .get(&class)
                    .cloned()
                    .unwrap_or(ammo_name.clone());
                text = hud
                    .str_default(assets, &current, "beltDescription")
                    .unwrap_or_default();
            }
            if crate::tnmmode::active() {
                // tnmHUDObjectSlot.UpdateItemText: a two-mode TNMWeapon shows its mode instead of the ammo, the
                // Moonlight Blade with its bolts on says so, and the mod's own throwables (and the hide-a-gun,
                // always) show their count.
                // uc: tnmHUDObjectSlot.UpdateItemText
                let fire_mode = matches!(find(&d, "busefiremode"), Some(Value::Bool(true)));
                if fire_mode && !text.is_empty() {
                    let key = if crate::tnmweapon::double_both(&class) { "belttextDoubleFire" } else { "belttextAltFire" };
                    text = match find(&d, key).or_else(|| find(&d, "belttext")) {
                        Some(Value::Str(t)) => t.clone(),
                        _ => text,
                    };
                } else if text.is_empty()
                    && class.eq_ignore_ascii_case("WeaponMoonlightBlade")
                    && crate::tnmweapon::moonlight_alt()
                {
                    if let Some(Value::Str(t)) = find(&d, "strOvercharged") {
                        text = t.clone();
                    }
                }
                let counted = [
                    "WeaponMine",
                    "WeaponPlasmaNade",
                    "WeaponTNMEMPGrenade",
                    "WeaponTNMLAM",
                    "WeaponTNMNanoVirusGrenade",
                    "WeaponTripBomb",
                    "WeaponMolBottle",
                    "WeaponTNMGasGrenade",
                    "WeaponFirewallBeacon",
                    "WeaponTNMHideAGun",
                ];
                if counted.iter().any(|c| crate::classtree::is_a(&class, c)) {
                    let n = hud_ammo(inv, &ammo_name, it);
                    if n > 1 || crate::classtree::is_a(&class, "WeaponTNMHideAGun") {
                        let label = hud.str_default(assets, "HUDObjectSlot", "CountLabel").unwrap_or_else(|| "COUNT:".into());
                        text = format!("{label} {n}");
                    }
                }
            } else if matches!(
                crate::tnmweapon::canon(class.as_str()),
                "WeaponNanoVirusGrenade" | "WeaponGasGrenade" | "WeaponEMPGrenade" | "WeaponLAM"
            ) {
                let n = hud_ammo(inv, &ammo_name, it);
                if n > 1 {
                    text = format!("COUNT: {n}");
                }
            }
            text
        }
        ItemKind::Pickup { .. } if crate::scripts::vitals::on() && crate::charged::is_charged(&class) => {
            let d = hud.defaults(assets, &class).to_vec();
            crate::gear::percent(it, &d).map_or_else(String::new, |p| format!("{p}%"))
        }
        ItemKind::Pickup { .. } if class != "NanoKeyRing" && it.count > 1 => {
            let label = hud
                .str_default(assets, &class, "CountLabel")
                .unwrap_or_else(|| "COUNT:".into());
            format!("{label} {}", it.count)
        }
        _ => String::new(),
    }
}

/// Grenade counts: the grenade's own ammo pool (AmmoType.AmmoAmount).
pub(super) fn hud_ammo(inv: &PlayerInventory, ammo: &str, it: &imsim_core::inventory::Item) -> u32 {
    inv.0
        .ammo
        .iter()
        .find(|x| x.0 == ammo)
        .map(|x| x.1)
        .unwrap_or(it.count)
}
