use super::*;

#[test]
fn float_format_matches_script() {
    assert_eq!(fmt_float(1.0 / 0.3, 0.1), "3.3");
    assert_eq!(fmt_float(2.0, 0.1), "2.0");
    assert_eq!(fmt_float(150.0, 1.0), "150");
    assert_eq!(pct(-0.1), "(-10%)");
}

/// INV_PREVIEW=<out.rgba> HUD_GAME=<root>: the inventory screen at 2x (1280 x 960 raw RGBA over grey).
#[test]
fn preview_inventory() {
    let (Ok(out), Ok(root)) = (std::env::var("INV_PREVIEW"), std::env::var("HUD_GAME")) else {
        return;
    };
    crate::uicanvas::set_hd(std::env::var_os("UI_HD").is_some());
    let root = std::path::PathBuf::from(root);
    let mut assets = RuntimeAssets {
        classes: unreal_pkg::classes::ClassDb::open(&root.join("System")),
        lib: dx_level::TexLib::new(&root),
        images: Default::default(),
        materials: Default::default(),
        fire: Vec::new(),
        sprites: Default::default(),
        shared_parts: Default::default(),
    };
    let mut hud = ClassicHud::default();
    let mut inv = PlayerInventory::default();
    for (c, n) in [
        ("WeaponPistol", 1),
        ("WeaponProd", 1),
        ("MedKit", 3),
        ("WeaponGEPGun", 1),
        ("Lockpick", 2),
        ("WeaponModAccuracy", 1),
        ("WeaponCombatKnife", 1),
    ] {
        let d = assets.classes.defaults(c);
        let def = crate::pickups::item_def(c, &d);
        inv.0.pick_up(&def, n);
    }
    // Item rotation: Pack turns what it needs to (INV_PREVIEW_PACK=1).
    if std::env::var_os("INV_PREVIEW_PACK").is_some() {
        inv.0.allow_rotate = true;
        let _ = inv.0.pack();
        if let Some(i) = inv.0.items.iter().position(|i| i.def.class == "WeaponGEPGun") {
            let p = inv.0.items[i].pos.unwrap();
            if !inv.0.items[i].rotated {
                let _ = inv.0.move_item_turned(i, p.0, p.1, true);
            }
        }
        for it in &inv.0.items {
            println!("INV {} {:?} {:?} rot {}", it.def.class, it.pos, it.def.inv_size, it.rotated);
        }
    }
    inv.0.ammo.push(("Ammo10mm".into(), 14));
    inv.0.ammo.push(("AmmoRocket".into(), 4));
    inv.0.ammo.push(("AmmoBattery".into(), 4));
    inv.0.credits = 180;
    let weapons = Weapons::default();
    let clips = Clips::default();
    let charged = crate::charged::ActiveCharged::default();
    let get = |hud: &mut ClassicHud, a: &mut RuntimeAssets, n: &str| hud.font(a, n).unwrap();
    let fonts = Fonts {
        headers: get(&mut hud, &mut assets, "FontMenuHeaders"),
        small: get(&mut hud, &mut assets, "FontMenuSmall"),
        small_ds: get(&mut hud, &mut assets, "FontMenuSmall_DS"),
        tiny: get(&mut hud, &mut assets, "FontTiny"),
    };
    let lay = layout(&fonts);
    let mut st = InvScreen::default();
    st.sel = Some(Sel::Item("WeaponPistol".into()));
    st.belt_sel = Some(1);
    st.status = "Pistol dropped".into();
    let view = View {
        inv: &inv.0,
        weapons: &weapons,
        clips: &clips,
        charged: &charged,
    };
    let (title, info) = item_info("WeaponPistol", &view, &mut assets);
    let rows = layout_rows(&info, &fonts);
    let s = 2;
    let mut c = Canvas::new(SCREEN_W, SCREEN_H, s);
    let fi = FrameInfo {
        credits: 180,
        unequip: None,
        enabled: vec![
            (Btn::Equip, true),
            (Btn::Use, false),
            (Btn::Drop, true),
            (Btn::ChangeAmmo, false),
        ],
    };
    draw_frame(
        &mut c,
        &mut hud,
        &mut assets,
        &fonts,
        &lay,
        &st,
        &Hit::None,
        &fi,
    );
    draw_items(
        &mut c,
        None,
        &mut hud,
        &mut assets,
        &fonts,
        &st,
        &view,
        &Hit::None,
        (0, 0),
    );
    draw_info(
        &mut c,
        &mut hud,
        &mut assets,
        &fonts,
        &st,
        &title,
        &rows,
        &view,
    );
    draw_details(&mut c, &mut hud, &mut assets, &fonts, &st);
    draw_belt(
        &mut c,
        &mut hud,
        &mut assets,
        &fonts,
        &st,
        &view,
        &Hit::None,
    );
    c.text(
        &fonts.small,
        STATUS.0 + 2,
        STATUS.1 + 1,
        STATUS.2,
        fonts.small.height,
        HAlign::Left,
        VAlign::Top,
        crate::menuui::h_col(9),
        &st.status,
    );
    let bytes: Vec<u8> =
        c.px.iter()
            .flat_map(|p| {
                let bg = [0.13f32, 0.15, 0.17];
                let o: Vec<u8> = (0..3)
                    .map(|k| ((p[k] + bg[k] * (1.0 - p[3])).min(1.0) * 255.0) as u8)
                    .collect();
                [o[0], o[1], o[2], 255]
            })
            .collect();
    std::fs::write(out, bytes).unwrap();
}
