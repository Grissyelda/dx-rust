//! Vending machines.

use super::*;

/// HUDVendingMachineWindow: the product picked (CurrentSelection), the two scroll areas and the status message
/// (StatusMessage: shown in the status line until `status_until` on the terminal clock).
pub(super) struct Vend {
    pub(super) sel: usize,
    pub(super) list_scroll: i32,
    pub(super) body_scroll: i32,
    pub(super) status: String,
    pub(super) status_until: f32,
    /// What the window shows of each product, the player's credits and vouchers (refreshed after a purchase).
    pub(super) rows: Vec<VendRow>,
    pub(super) credits: u32,
    pub(super) vouchers: i32,
}

pub(super) struct VendRow {
    pub(super) name: String,
    /// "c150" or FREE.
    pub(super) cost: String,
    pub(super) desc: String,
    pub(super) icon: String,
    /// "Owned:" / "Viable:" and its value.
    pub(super) owned_label: String,
    pub(super) owned: String,
}

/// Fill the vending window's rows from the machine and the player's inventory.
pub(super) fn refresh_vend(v: &mut Vend, actor: usize, wx: &mut Wx) {
    let w = "HUDVendingMachineWindow";
    let (products, takes) = {
        let d = wx.data.get(&actor).unwrap();
        (d.products.clone(), d.vend_vouchers)
    };
    v.vouchers = if takes { vouchers(wx.flags) - VOUCHERS_SPENT.load(Ordering::Relaxed) } else { 0 };
    v.credits = wx.inv.0.credits;
    let free = txt(wx.hud, wx.assets, w, "strFree", "FREE");
    v.rows = products
        .iter()
        .map(|(class, cost)| {
            let name = vend_name(class, wx.hud, wx.assets);
            let d = wx.hud.defaults(wx.assets, class).to_vec();
            let desc = match find(&d, "Description") {
                Some(Value::Str(t)) => t.clone(),
                _ => String::new(),
            };
            let icon = match find(&d, "Icon") {
                Some(Value::Path(t)) if t != "None" => t.clone(),
                _ => String::new(),
            };
            let (key, owned) = vend_owned(class, wx.inv, wx.hud, wx.assets);
            let owned_label = txt(wx.hud, wx.assets, w, key, if key == "strViable" { "Viable:" } else { "Owned:" });
            let cost = if v.vouchers > 0 { free.clone() } else { format!("c{cost}") };
            VendRow { name, cost, desc, icon, owned_label, owned }
        })
        .collect();
    if v.sel >= v.rows.len() {
        v.sel = 0;
    }
}

/// The vending window (HUDVendingMachineWindow.CreateControls' layout): credits (and vouchers) at the top left, the
/// product list with prices, and for the product picked its name, price, what the player has of it, the machine's
/// stock line, its icon and its description.
pub(super) fn draw_vending(u: &mut Ui<Wid>, v: &mut Vend, wx: &Dv, actor: usize, dx: i32, dy: i32, g: &Geo) {
    let w = "HUDVendingMachineWindow";
    let f = u.f;
    let fsm = f.small.clone();
    let fh = f.headers.clone();
    let credits = txt(u.hud, u.assets, w, "strCredits", "Credits: c%i").replacen("%i", &v.credits.to_string(), 1);
    u.text(&fh, dx + 15, dy + 5, 140, 13, HAlign::Left, VAlign::Top, m_col(8), &credits);
    if v.vouchers > 0 {
        let s = txt(u.hud, u.assets, w, "strVouchers", "Vouchers: %i").replacen("%i", &v.vouchers.to_string(), 1);
        u.text(&fh, dx + 157, dy + 5, 140, 13, HAlign::Left, VAlign::Top, m_col(8), &s);
    }
    let rows: Vec<Vec<String>> = v.rows.iter().map(|r| vec![r.name.clone(), r.cost.clone()]).collect();
    list(u, L_LIST, (dx + 54, dy + 29, 340, 350), &[230, 100], &rows, Some(v.sel), &mut v.list_scroll, false);
    let Some(r) = v.rows.get(v.sel) else { return };
    let labels = [
        txt(u.hud, u.assets, w, "strName", "Name:"),
        txt(u.hud, u.assets, w, "strCost", "Cost:"),
        r.owned_label.clone(),
        txt(u.hud, u.assets, w, "strBuys", "Sells:"),
    ];
    let uses = wx.data.get(&actor).map_or(0, |d| d.vend_uses);
    let values = [r.name.clone(), r.cost.clone(), r.owned.clone(), uses.max(0).to_string()];
    for (k, (l, val)) in labels.iter().zip(values.iter()).enumerate() {
        let y = dy + 26 + 14 * k as i32;
        u.text(&fh, dx + 418, y, 60, 13, HAlign::Left, VAlign::Top, m_col(8), l);
        u.text(&fsm, dx + 478, y, 200, 13, HAlign::Left, VAlign::Top, m_col(8), val);
    }
    if !r.icon.is_empty() {
        if let Some(tx) = u.hud.tex(u.assets, &r.icon) {
            u.c.texture(dx + 688, dy + 26, tx.w as i32, tx.h as i32, 0, 0, &tx, Style::Masked, WHITE);
        }
    }
    let desc = r.desc.clone();
    text_area(u, L_BODY, (dx + 413, dy + 88, 335, 290), &desc, false, &mut v.body_scroll);
    let _ = g;
}

/// HUDVendingMachineWindow's client art (clientTextures, three across, two down).
pub(super) fn vend_textures(hud: &mut ClassicHud, assets: &mut RuntimeAssets) -> Vec<&'static str> {
    static TEX: std::sync::OnceLock<Vec<&'static str>> = std::sync::OnceLock::new();
    TEX.get_or_init(|| {
        let d = hud.defaults(assets, "HUDVendingMachineWindow");
        let mut v: Vec<(u32, String)> = d
            .iter()
            .filter(|p| p.name.eq_ignore_ascii_case("clientTextures"))
            .filter_map(|p| match &p.value {
                Value::Path(t) if t != "None" => Some((p.index, t.clone())),
                _ => None,
            })
            .collect();
        v.sort();
        v.into_iter().map(|(_, t)| &*Box::leak(t.into_boxed_str())).collect()
    })
    .clone()
}

/// ABI_VoucherUses: free purchases at the machines that take them (Mission 23).
pub(super) fn vouchers(fl: &imsim_core::flags::FlagBase) -> i32 {
    match fl.get("ABI_VoucherUses") {
        Some(imsim_core::flags::FlagValue::Int(n)) => *n,
        _ => 0,
    }
}

/// Vouchers spent at a machine this frame (applied to the flags by computer_system).
pub(super) static VOUCHERS_SPENT: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);

/// Products dispensed: (class, where, velocity), thrown into the world by computer_system.
pub(super) static DISPENSED: Mutex<Vec<(String, DVec3, DVec3)>> = Mutex::new(Vec::new());

/// HUDVendingMachineWindow.GetName: the product's ItemName, with a few long names shortened (LAM, EMP grenade,
/// decaf coffee, and weapon mods reduced to what's in their brackets + "Mod").
pub(super) fn vend_name(class: &str, hud: &mut ClassicHud, assets: &mut RuntimeAssets) -> String {
    let w = "HUDVendingMachineWindow";
    let is = |c: &str| crate::classtree::is_a(class, c);
    if is("WeaponLAM") || is("WeaponTNMLAM") {
        return txt(hud, assets, w, "strShortLAM", "LAM");
    }
    if is("WeaponEMPGrenade") || is("WeaponTNMEMPGrenade") {
        return txt(hud, assets, w, "strShortEMP", "EMP Grenade");
    }
    if is("PlasticCoffeeDecaf") {
        return txt(hud, assets, w, "strShortCoffee", "Decaf Coffee");
    }
    let name = match find(hud.defaults(assets, class), "ItemName") {
        Some(Value::Str(n)) => n.clone(),
        _ => class.to_string(),
    };
    if is("WeaponMod") {
        if let (Some(a), Some(b)) = (name.find('('), name.rfind(')')) {
            if b > a {
                return format!("{} {}", &name[a + 1..b], txt(hud, assets, w, "strMod", "Mod"));
            }
        }
    }
    name
}

/// What the player already has of a product (HUDVendingMachineWindow.ListSelectionChanged): ammo as amount / max,
/// stacking pickups as copies / max, weapons as their ammo, anything else as a count. (label key, text)
pub(super) fn vend_owned(class: &str, inv: &PlayerInventory, hud: &mut ClassicHud, assets: &mut RuntimeAssets) -> (&'static str, String) {
    let d = hud.defaults(assets, class).to_vec();
    let int = |d: &[Property], k: &str| match find(d, k) {
        Some(Value::Int(n)) => *n,
        _ => 0,
    };
    let ammo_of = |c: &str| inv.0.ammo.iter().find(|(a, _)| a.eq_ignore_ascii_case(c)).map_or(0, |(_, n)| *n);
    let is = |c: &str| crate::classtree::is_a(class, c);
    if is("Ammo") {
        return ("strQuant", format!("{}/{}", ammo_of(class), int(&d, "MaxAmmo")));
    }
    if is("WeaponMod") {
        // Viable: weapons carried that could still take it (counted by the game's own rules in weapons.rs).
        return ("strViable", "?".into());
    }
    if is("DeusExWeapon") {
        if let Some(Value::Path(a)) = find(&d, "AmmoName") {
            let a = a.rsplit('.').next().unwrap_or(a).to_string();
            if !a.eq_ignore_ascii_case("AmmoNone") {
                let ad = hud.defaults(assets, &a).to_vec();
                // Grenades and other weapons that are their own ammo count that ammo.
                if matches!(find(&ad, "PickupViewMesh"), Some(Value::Path(m)) if m.ends_with("TestBox")) {
                    return ("strQuant", format!("{}/{}", ammo_of(&a), int(&ad, "MaxAmmo")));
                }
            }
        }
    }
    let have: u32 = inv.0.items.iter().filter(|i| i.def.class.eq_ignore_ascii_case(class)).map(|i| i.count.max(1)).sum();
    let max = int(&d, "MaxCopies");
    if is("DeusExPickup") && max > 1 {
        ("strQuant", format!("{have}/{max}"))
    } else {
        ("strQuant", have.to_string())
    }
}
