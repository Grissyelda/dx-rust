//! What the info pane says about an item.

use super::*;

pub(crate) fn find_ci<'a>(p: &'a [Property], n: &str) -> Option<&'a Value> {
    p.iter()
        .find(|x| x.index == 0 && x.name.eq_ignore_ascii_case(n))
        .map(|x| &x.value)
}

pub(crate) fn str_p(p: &[Property], n: &str) -> String {
    match find_ci(p, n) {
        Some(Value::Str(s)) => s.clone(),
        _ => String::new(),
    }
}

pub(crate) fn int_p(p: &[Property], n: &str, d: i32) -> i32 {
    match find_ci(p, n) {
        Some(Value::Int(v)) => *v,
        Some(Value::Byte(v)) => *v as i32,
        Some(Value::Float(v)) => *v as i32,
        _ => d,
    }
}

pub(crate) fn float_p(p: &[Property], n: &str, d: f32) -> f32 {
    match find_ci(p, n) {
        Some(Value::Float(v)) => *v,
        Some(Value::Int(v)) => *v as f32,
        Some(Value::Byte(v)) => *v as f32,
        _ => d,
    }
}

pub(super) fn bool_p(p: &[Property], n: &str) -> bool {
    matches!(find_ci(p, n), Some(Value::Bool(true)))
}

pub(super) fn class_p(p: &[Property], n: &str) -> Option<String> {
    match find_ci(p, n) {
        Some(Value::Path(s)) if !s.ends_with(".None") && s != "None" => {
            Some(s.rsplit('.').next().unwrap_or("").to_string())
        }
        _ => None,
    }
}

/// Labels carry "|&" before the accelerator letter.
pub(crate) fn label(s: &str) -> String {
    s.replace("|&", "")
}

/// uc: DeusExWeapon.FormatFloatString
/// DeusExWeapon.FormatFloatString.
pub(super) fn fmt_float(value: f32, precision: f32) -> String {
    let mut s = format!("{}", value as i32);
    if precision < 1.0 {
        let frac = value - (value as i32) as f32;
        s = format!(
            "{s}.{}",
            (0.5 * precision + frac * (1.0 / precision)) as i32
        );
    }
    s
}

/// uc: DeusExWeapon.BuildPercentString
/// DeusExWeapon.BuildPercentString.
pub(super) fn pct(value: f32) -> String {
    let n = (value * 100.0).abs() as i32;
    format!("({}{}%)", if value < 0.0 { "-" } else { "+" }, n)
}

/// Everything the screen needs about the player's stuff, read once per frame.
pub(super) struct View<'a> {
    pub(super) inv: &'a imsim_core::inventory::Inventory,
    pub(super) weapons: &'a Weapons,
    pub(super) clips: &'a Clips,
    pub(super) charged: &'a crate::charged::ActiveCharged,
}

impl View<'_> {
    /// An item by its key (its class, or class#uid when several of it are carried).
    pub(super) fn item(&self, key: &str) -> Option<(usize, &imsim_core::inventory::Item)> {
        self.inv
            .items
            .iter()
            .enumerate()
            .find(|(_, i)| i.key() == key)
    }
    /// The ammo a weapon has loaded (AmmoName, or what CycleAmmo picked).
    /// Mods are on it.
    pub(super) fn modded(&self, class: &str) -> bool {
        self.weapons.mods.contains_key(class)
    }
    pub(super) fn loaded_ammo(&self, class: &str, d: &[Property]) -> Option<String> {
        self.weapons
            .loaded_ammo
            .get(class)
            .cloned()
            .or_else(|| class_p(d, "AmmoName").filter(|a| a != "AmmoNone"))
    }
    /// AmmoType.AmmoAmount: rounds in boxes plus the ones loaded in weapons using that ammo.
    pub(super) fn ammo_amount(&self, ammo: &str, assets: &mut RuntimeAssets) -> i32 {
        let pool = self
            .inv
            .ammo
            .iter()
            .find(|x| x.0 == ammo)
            .map(|x| x.1 as i32)
            .unwrap_or(0);
        let mut loaded = 0;
        for it in &self.inv.items {
            if it.def.kind != ItemKind::Weapon {
                continue;
            }
            let d = assets.classes.defaults(&it.def.class);
            if int_p(&d, "ReloadCount", 0) > 0
                && self.loaded_ammo(&it.def.class, &d).as_deref() == Some(ammo)
            {
                loaded += *self.clips.0.get(&it.def.class).unwrap_or(&0) as i32;
            }
        }
        pool + loaded
    }
    pub(super) fn in_hand(&self, class: &str) -> bool {
        self.weapons
            .held
            .as_ref()
            .is_some_and(|h| h.stats.class == class && h.state != WState::Lowering)
            || self.weapons.pending_class.as_deref() == Some(class)
    }
}

/// The ammo classes a weapon takes (AmmoNames[], or AmmoName alone).
pub(super) fn ammo_names(d: &[Property]) -> Vec<String> {
    let mut v: Vec<(u32, String)> = d
        .iter()
        .filter(|x| x.name.eq_ignore_ascii_case("AmmoNames"))
        .filter_map(|x| match &x.value {
            Value::Path(s) if !s.ends_with(".None") => {
                Some((x.index, s.rsplit('.').next().unwrap_or("").to_string()))
            }
            _ => None,
        })
        .collect();
    v.sort_by_key(|x| x.0);
    v.into_iter().map(|x| x.1).collect()
}

/// WeaponMod.CanUpgradeWeapon (without changing anything).
pub(super) fn mod_fits(mod_class: &str, w: &WeaponStats, m: Option<&ModState>) -> bool {
    let mut st = m.cloned().unwrap_or_default();
    fit_mod(mod_class, w, &mut st)
}

/// The info panel for a selected item (Inventory.UpdateInfo and its overrides).
/// uc: DeusExPickup.UpdateInfo
/// uc: DeusExAmmo.UpdateInfo
/// uc: ChargedPickup.UpdateInfo
/// uc: MedKit.UpdateInfo
/// uc: BioelectricCell.UpdateInfo
/// uc: WeaponMod.UpdateInfo
/// uc: AugmentationCannister.UpdateInfo
/// uc: AugmentationUpgradeCannister.UpdateInfo
/// uc: Skill.UpdateInfo
pub(super) fn item_info(key: &str, view: &View, assets: &mut RuntimeAssets) -> (String, Vec<Row>) {
    let class = class_of(key);
    let d = assets.classes.defaults(class);
    let name = str_p(&d, "ItemName");
    let desc = str_p(&d, "Description");
    let Some((_, it)) = view.item(key) else {
        return (name, vec![]);
    };
    let count = it.count;
    match &it.def.kind {
        ItemKind::Weapon => weapon_info(class, &d, view, assets),
        _ => {
            let mut rows = Vec::new();
            let count_label = str_p(&d, "CountLabel");
            let copies = int_p(&d, "maxCopies", 1) > 1 || bool_p(&d, "bCanHaveMultipleCopies");
            if crate::tnmitems::is_medkit(class) {
                rows.push(Row::Text(format!(
                    "{desc}\n\n\n{}\n\n{count_label} {count}",
                    str_p(&d, "MustBeUsedOn")
                )));
            } else if class == "BioelectricCell" {
                rows.push(Row::Text(format!(
                    "{desc}\n\nRecharges {} Energy Units\n\n{count_label} {count}",
                    int_p(&d, "rechargeAmount", 25)
                )));
            } else if class.starts_with("WeaponMod") {
                rows.push(Row::Text(format!(
                    "{desc}\n\n{}",
                    str_p(&d, "DragToUpgrade")
                )));
            } else if class.starts_with("Augmentation") {
                rows.push(Row::Text(format!(
                    "{desc}\n\n{}",
                    str_p(&d, "MustBeUsedOn")
                )));
            } else if let Some(p) = crate::gear::percent(it, &d) {
                let mut t = format!("{desc}\n\n{}", str_p(&d, "ChargeRemainingLabel").replacen("%d", &p.to_string(), 1).replace("%%", "%"));
                if let Some(g) = crate::scripts::vitals::gear(class) {
                    t += "\n\n";
                    t += &if g.once { str_p(&d, "BiocellRechargeAmountLabel2") } else { str_p(&d, "BiocellRechargeAmountLabel").replacen("%d", &g.cell.to_string(), 1).replace("%%", "%") };
                }
                t += &format!("\n\n{count_label} {count}");
                rows.push(Row::Text(t));
            } else if crate::charged::is_charged(class) {
                let charge = view
                    .charged
                    .0
                    .iter()
                    .find(|c| c.class == class)
                    .map(|c| c.charge / c.max.max(1.0) * 100.0)
                    .unwrap_or(100.0);
                rows.push(Row::Text(format!(
                    "{desc}\n\n{} {}%",
                    str_p(&d, "ChargeRemainingLabel"),
                    charge as i32
                )));
            } else if copies {
                rows.push(Row::Text(format!("{desc}\n\n{count_label} {count}")));
            } else {
                rows.push(Row::Text(desc));
            }
            (name, rows)
        }
    }
}

/// uc: DeusExWeapon.UpdateInfo
/// DeusExWeapon.UpdateInfo. Its ammo part: the loaded type and every other type the weapon takes, n/a for melee
/// weapons and ones without a clip.
/// uc: DeusExWeapon.UpdateAmmoInfo
pub(super) fn weapon_info(
    class: &str,
    d: &[Property],
    view: &View,
    assets: &mut RuntimeAssets,
) -> (String, Vec<Row>) {
    let name = str_p(d, "ItemName");
    let mut rows = Vec::new();
    if crate::augmentique::active() && crate::augmentique::skin_count(class) > 1 {
        rows.push(Row::Skin(format!("Current Skin: {}", crate::augmentique::skin_name(class))));
    }
    rows.extend([Row::Text("Weapon Stats:".into()), Row::Line]);
    let names = ammo_names(d);
    let h2h = bool_p(d, "bHandToHand");
    let reload = int_p(d, "ReloadCount", 0);
    let ammo_name = class_p(d, "AmmoName").unwrap_or_else(|| "AmmoNone".into());
    let current = view
        .loaded_ammo(class, d)
        .unwrap_or_else(|| ammo_name.clone());
    let mut buttons = Vec::new();
    if !names.is_empty() {
        for a in &names {
            let n = view.ammo_amount(a, assets);
            buttons.push((a.clone(), n > 0, n, *a == current));
        }
    } else if ammo_name != "AmmoNone" && !h2h && reload != 0 {
        let n = view.ammo_amount(&ammo_name, assets);
        buttons.push((ammo_name.clone(), n > 0, n, true));
    }
    let has_buttons = !buttons.is_empty();
    if has_buttons {
        rows.push(Row::Ammo(buttons));
        rows.push(Row::Line);
    }
    let ammo_item =
        |a: &str, assets: &mut RuntimeAssets| crate::pickups::display_name(&mut assets.classes, a);
    if ammo_name != "AmmoNone" && !h2h && reload != 0 {
        rows.push(Row::Item(
            "Ammo loaded:".into(),
            ammo_item(&current, assets),
            false,
        ));
    }
    let mut types = if ammo_name == "AmmoNone" || h2h || reload == 0 {
        "N/A".to_string()
    } else {
        ammo_item(&current, assets)
    };
    for a in names.iter().filter(|a| **a != current) {
        types = format!("{types}\n{}", ammo_item(a, assets));
    }
    rows.push(Row::Item("Ammo type(s):".into(), types, false));
    let base = weapon_stats(class, d);
    let modst = view.weapons.mods.get(class).cloned().unwrap_or_default();
    let mut w = base.clone();
    // The Nameless Mod's Legendary mode: the weapon's title and what its attributes do.
    let leg = crate::legendary::mask_of(class);
    if leg != 0 {
        let base_name = match unreal_pkg::props::find(d, "ItemName") {
            Some(unreal_pkg::props::Value::Str(s)) => s.clone(),
            _ => class.to_string(),
        };
        rows.push(Row::Text(crate::legendary::item_name(&mut assets.classes, leg, &base_name)));
        for t in crate::legendary::descriptions(&mut assets.classes, leg, class) {
            rows.push(Row::Text(t));
        }
        rows.push(Row::Line);
    }
    if let Some(w) = w.as_mut() {
        apply_mods(w, &modst);
        crate::legendary::apply_stats(w, leg, false);
        // WeaponLaser.UpdateInfo (The Nameless Mod): a scope on it earns achEMP.
        if w.has_scope && crate::tnmmode::active() && crate::classtree::is_a(class, "WeaponLaser") {
            crate::tnmach::unlock("achEMP");
        }
    }
    let hit = int_p(d, "HitDamage", 0);
    let aoe = int_p(d, "AreaOfEffect", 0);
    let instant = bool_p(d, "bInstantHit");
    let dmg = if aoe == 1 {
        hit * if instant { 5 } else { 3 }
    } else {
        hit
    };
    rows.push(Row::Item("Base damage:".into(), dmg.to_string(), false));
    let clip_mod = modst.clip != 0.0;
    let mut s = if reload == 0 || h2h {
        "N/A".to_string()
    } else {
        format!("{reload} RDS")
    };
    if clip_mod {
        s = format!(
            "{s} {} = {} RDS",
            pct(modst.clip),
            w.as_ref().map_or(reload as u32, |w| w.reload_count)
        );
    }
    rows.push(Row::Item("Clip size:".into(), s, clip_mod));
    let shot = float_p(d, "ShotTime", 0.5);
    let s = if reload == 0 || h2h {
        "N/A".to_string()
    } else {
        format!(
            "{}, {} RDS/SEC",
            if bool_p(d, "bAutomatic") {
                "AUTO"
            } else {
                "SINGLE"
            },
            fmt_float(1.0 / shot.max(0.01), 0.1)
        )
    };
    rows.push(Row::Item("Rate of fire:".into(), s, false));
    let rt = float_p(d, "ReloadTime", 2.0);
    let rmod = modst.reload != 0.0;
    let mut s = if reload == 0 || h2h {
        "N/A".to_string()
    } else {
        format!("{} SEC", fmt_float(rt, 0.1))
    };
    if rmod {
        s = format!(
            "{s} {} = {} SEC",
            pct(modst.reload),
            fmt_float(w.as_ref().map_or(rt, |w| w.reload_time), 0.1)
        );
    }
    rows.push(Row::Item("Reload time:".into(), s, rmod));
    let rec = float_p(d, "recoilStrength", 0.0);
    let cmod = modst.recoil != 0.0;
    let mut s = fmt_float(rec, 0.01);
    if cmod {
        s = format!(
            "{s} {} = {}",
            pct(modst.recoil),
            fmt_float(w.as_ref().map_or(rec, |w| w.recoil), 0.01)
        );
    }
    rows.push(Row::Item("Recoil:".into(), s, cmod));
    let acc = float_p(d, "BaseAccuracy", 0.5);
    let cur_acc = w.as_ref().map_or(acc, |w| w.base_accuracy);
    let m = (acc - cur_acc) * 0.5;
    let mut s = format!("{}%", ((2.0 - acc) * 50.0) as i32);
    if m != 0.0 {
        s = format!(
            "{s} {} = {}%",
            pct(m),
            ((100.0 * m + (2.0 - acc) * 50.0) as i32).min(100)
        );
    }
    rows.push(Row::Item("Base Accuracy:".into(), s, m != 0.0));
    let ar = float_p(d, "AccurateRange", 0.0);
    let gmod = modst.range != 0.0;
    let mut s = if h2h {
        "N/A".to_string()
    } else {
        format!("{} FT", fmt_float(ar / 16.0, 1.0))
    };
    if gmod {
        s = format!(
            "{s} {} = {} FT",
            pct(modst.range),
            fmt_float(w.as_ref().map_or(ar, |w| w.accurate_range) / 16.0, 1.0)
        );
    }
    rows.push(Row::Item("Acc. range:".into(), s, gmod));
    let s = if h2h {
        "N/A".to_string()
    } else {
        format!("{} FT", fmt_float(float_p(d, "maxRange", 0.0) / 16.0, 1.0))
    };
    rows.push(Row::Item("Max. range:".into(), s, false));
    rows.push(Row::Item(
        "Mass:".into(),
        format!("{} LBS", fmt_float(float_p(d, "Mass", 0.0), 1.0)),
        false,
    ));
    for (lab, can, has_def, has_now) in [
        (
            "Laser sight:",
            bool_p(d, "bCanHaveLaser"),
            bool_p(d, "bHasLaser"),
            bool_p(d, "bHasLaser") || modst.laser,
        ),
        (
            "Scope:",
            bool_p(d, "bCanHaveScope"),
            bool_p(d, "bHasScope"),
            bool_p(d, "bHasScope") || modst.scope,
        ),
        (
            "Silencer:",
            bool_p(d, "bCanHaveSilencer"),
            bool_p(d, "bHasSilencer"),
            bool_p(d, "bHasSilencer") || modst.silencer,
        ),
    ] {
        let s = if can {
            if has_now {
                "YES"
            } else {
                "NO"
            }
        } else {
            "N/A"
        };
        rows.push(Row::Item(
            lab.into(),
            s.into(),
            can && has_now && has_def != has_now,
        ));
    }
    let skill = class_p(d, "GoverningSkill")
        .map(|s| str_p(&assets.classes.defaults(&s), "SkillName"))
        .unwrap_or_default();
    rows.push(Row::Item("Skill:".into(), skill, false));
    rows.push(Row::Line);
    rows.push(Row::Text(str_p(d, "Description")));
    if has_buttons {
        let ad = assets.classes.defaults(&current);
        rows.push(Row::Line);
        rows.push(Row::Text(format!(
            "{}\n{}",
            crate::pickups::display_name(&mut assets.classes, &current),
            str_p(&ad, "Description")
        )));
    }
    (name, rows)
}

/// PersonaScreenInventory.UpdateAmmoDisplay.
pub(super) fn ammo_list(view: &View, show_desc: bool, assets: &mut RuntimeAssets) -> (String, Vec<Row>) {
    let mut rows = vec![
        Row::Checkbox("Show Ammo Descriptions".into(), show_desc),
        Row::Line,
    ];
    let mut classes: Vec<String> = view.inv.ammo.iter().map(|a| a.0.clone()).collect();
    for it in &view.inv.items {
        if it.def.kind == ItemKind::Weapon {
            let d = assets.classes.defaults(&it.def.class);
            if let Some(a) = view.loaded_ammo(&it.def.class, &d) {
                if !classes.contains(&a) {
                    classes.push(a);
                }
            }
        }
    }
    let mut n = 0;
    for a in classes {
        let d = assets.classes.defaults(&a);
        if d.is_empty() || matches!(find_ci(&d, "bShowInfo"), Some(Value::Bool(false))) {
            continue;
        }
        let amount = view.ammo_amount(&a, assets);
        let name = str_p(&d, "ItemName");
        let text = if show_desc {
            format!("{name} (Rounds: {amount})\n\n{}", str_p(&d, "Description"))
        } else {
            format!("{name}\n\nRounds: {amount}")
        };
        rows.push(Row::AmmoEntry(a.clone(), text));
        rows.push(Row::Line);
        n += 1;
    }
    if n == 0 {
        return (
            "Ammunition".into(),
            vec![Row::Text("No Ammo Available".into())],
        );
    }
    ("Ammunition".into(), rows)
}

/// The Nameless Mod's string arrays (strFistName[i]...).
pub(super) fn str_at(p: &[Property], n: &str, i: u32) -> String {
    p.iter()
        .find(|x| x.name.eq_ignore_ascii_case(n) && x.index == i)
        .and_then(|x| match &x.value {
            Value::Str(s) => Some(s.clone()),
            _ => None,
        })
        .unwrap_or_default()
}

/// A picture a mod's window script names in one of its functions (`SetBackground(texture'Name')`), skipping the
/// frame textures: its full path, resolved through that class's package.
pub(super) fn script_icon(assets: &mut RuntimeAssets, class: &str, func: &str, skip: &str) -> Option<String> {
    let src = assets.classes.script_text(class)?;
    let lo = src.to_ascii_lowercase();
    let at = lo.find(&format!("function {}", func.to_ascii_lowercase()))?;
    let body = &src[at..];
    let end = body[1..].find("\nfunction ").map(|e| e + 1).unwrap_or(body.len());
    for piece in body[..end].split("SetBackground(texture'").skip(1) {
        let name = piece.split('\'').next().unwrap_or("");
        if name.is_empty() || name.to_ascii_lowercase().starts_with(&skip.to_ascii_lowercase()) {
            continue;
        }
        return Some(assets.classes.resolve_ref(class, name, "Texture").unwrap_or_else(|| name.to_string()));
    }
    None
}

// uc: tnmPersonaScreenInventory.UpdatefistDisplay, tnmPersonaInventoryInfoWindow.AddFistInfoWindows
/// The gloves: bare hands always, then each kind he has, each its name and description; the one worn marked.
pub(super) fn fists_info(assets: &mut RuntimeAssets) -> (String, Vec<Row>) {
    let cls = "tnmPersonaInventoryInfoWindow";
    let d = assets.classes.defaults(cls);
    let title = str_p(&assets.classes.defaults("tnmPersonaScreenInventory"), "fiststitle");
    let mut rows = vec![Row::Line];
    let worn = crate::trestkon::fist_type();
    for (ft, func) in [(0u8, "AddNormalFist"), (1, "AddSpikeFist"), (2, "AddShockFist"), (3, "AddStunFist"), (4, "AddBanFist")] {
        if ft > 0 && !crate::trestkon::has_fist(ft) {
            continue;
        }
        let icon = script_icon(assets, cls, func, "FistIconBackground").unwrap_or_default();
        let text = str_at(&d, "strFistName", ft as u32) + &str_at(&d, "strFistDescription", ft as u32);
        rows.push(Row::Icon(icon, text, Some(ft), worn == ft));
        rows.push(Row::Line);
    }
    (title, rows)
}

// uc: tnmPersonaScreenInventory.UpdateAccessoryDisplay, tnmPersonaInventoryInfoWindow.AddAccessoryInfoWindows
/// What he carries that isn't an item: the subway pass, the program disk, the ID card, the USB stick, the ABI
/// vouchers (with how many are left), and the binoculars and poster tube when he has them.
/// The accessory row that is the Jukebox's button (a fist row's number otherwise).
pub(super) const JUKEBOX_BUTTON: u8 = 255;

pub(super) fn accessories_info(view: &View, flags: &imsim_core::flags::FlagBase, assets: &mut RuntimeAssets) -> (String, Vec<Row>) {
    let cls = "tnmPersonaInventoryInfoWindow";
    let d = assets.classes.defaults(cls);
    let title = str_p(&assets.classes.defaults("tnmPersonaScreenInventory"), "accessoriesTitle");
    let src = assets.classes.script_text(cls).unwrap_or_default();
    // Each AddAccessory(Texture'Pkg.Group.Name', strXTitle, strXDescription) of the function, in order, with the
    // flag that guards it.
    let mut rows = vec![Row::Line];
    let mut found = false;
    let vouchers = match flags.get("ABI_VoucherUses") {
        Some(imsim_core::flags::FlagValue::Int(n)) => *n,
        _ => 0,
    };
    let lo = src.to_ascii_lowercase();
    if let Some(at) = lo.find("function addaccessoryinfowindows") {
        let body = &src[at..];
        let end = body[1..].find("\nfunction ").map(|e| e + 1).unwrap_or(body.len());
        let mut guard: Option<(String, bool)> = None;
        for line in body[..end].lines() {
            let l = line.trim();
            let ll = l.to_ascii_lowercase();
            if ll.starts_with("if") {
                guard = None;
                if let Some(q) = l.find("GetBool('") {
                    let f = l[q + 9..].split('\'').next().unwrap_or("").to_string();
                    guard = Some((f, true));
                } else if let Some(q) = l.find("GetInt('") {
                    let f = l[q + 8..].split('\'').next().unwrap_or("").to_string();
                    guard = Some((f, false));
                }
                continue;
            }
            let Some(q) = l.find("AddAccessory(Texture'") else { continue };
            let Some((g, is_bool)) = guard.take() else { continue };
            let on = if is_bool {
                flags.get_bool(&g)
            } else {
                matches!(flags.get(&g), Some(imsim_core::flags::FlagValue::Int(n)) if *n > 0)
            };
            if !on {
                continue;
            }
            let rest = &l[q + 21..];
            let tex = rest.split('\'').next().unwrap_or("").to_string();
            let args: Vec<&str> = rest.split(',').skip(1).map(|a| a.trim().trim_end_matches(')').trim_end_matches(';').trim()).collect();
            let (t, de) = (args.first().copied().unwrap_or(""), args.get(1).copied().unwrap_or(""));
            let mut text = str_p(&d, t) + &str_p(&d, de);
            if !is_bool {
                text += &format!(" {vouchers}");
            }
            rows.push(Row::Icon(tex, text, None, false));
            rows.push(Row::Line);
            found = true;
        }
    }
    for class in ["TNMBinoculars", "PosterTube"] {
        if view.inv.items.iter().any(|i| crate::classtree::is_a(&i.def.class, class)) {
            let cd = assets.classes.defaults(class);
            let icon = class_p_full(&cd, if class == "PosterTube" { "Icon" } else { "largeIcon" }).unwrap_or_default();
            rows.push(Row::Icon(icon, format!("{}\n{}", str_p(&cd, "ItemName"), str_p(&cd, "Description")), None, false));
            rows.push(Row::Line);
            found = true;
        }
    }
    // The music player, once the sword is unlocked (a game won): a button that opens the Jukebox.
    // uc: tnmPersonaInventoryInfoWindow.AddAccessoryInfoWindows, tnmPersonaInventoryInfoWindow.AddAccessory
    if crate::tnminvasion::unlocked() {
        let text = str_p(&d, "strMusicPlayerTitle") + &str_p(&d, "strMusicPlayerDescription");
        rows.push(Row::Icon("TNMGUI.UI.IconMusicPlayer".into(), text, Some(JUKEBOX_BUTTON), false));
        rows.push(Row::Line);
        found = true;
    }
    if !found {
        return (str_p(&d, "strAccessories"), vec![Row::Text(str_p(&d, "strNoAccessories"))]);
    }
    (title, rows)
}

/// NanoKeyRing.UpdateInfo: "Nano Keys Available:", a line, each key's description (newest first: GiveKey adds
/// to the front of KeyList), a line and the ring's Description; "No Nano Keys Available!" when it's empty.
pub(super) fn keyring_info(assets: &mut RuntimeAssets) -> (String, Vec<Row>) {
    let d = assets.classes.defaults("NanoKeyRing");
    let keys = crate::keys::list();
    if keys.is_empty() {
        return (str_p(&d, "ItemName"), vec![Row::Text(str_p(&d, "NoKeys"))]);
    }
    let mut rows = vec![Row::Text(str_p(&d, "KeysAvailableLabel")), Row::Line];
    for (_, desc) in keys.iter().rev() {
        rows.push(Row::Text(format!("  {desc}")));
    }
    rows.push(Row::Line);
    rows.push(Row::Text(str_p(&d, "Description")));
    (str_p(&d, "ItemName"), rows)
}
