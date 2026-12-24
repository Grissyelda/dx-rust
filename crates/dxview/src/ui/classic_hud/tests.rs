use super::*;

#[test]
fn compass_strip_wraps() {
    // Facing true north: the strip's 0 sits mid-window.
    assert_eq!(compass_positions(0, 0).0, 27);
    // A quarter turn moves it 60 units left.
    let (d, w) = compass_positions(16384, 0);
    assert_eq!(d, 27 - 60);
    assert_eq!(w, d + 240);
}

#[test]
fn clips_like_the_script() {
    // Pistol: 6 per clip, 4 loaded, 10 in reserve (14 total): 4 in the clip, 2 clips.
    assert_eq!(ammo_counts(6, true, 14, 4), (4, 2));
    assert_eq!(ammo_counts(6, true, 0, 0), (0, 0));
    assert_eq!(ammo_counts(0, false, 0, 0), (1, 0));
}

#[test]
fn hurt_part_flashes_then_settles() {
    let mut p = BodyPart::default();
    assert_eq!(p.color(0.0, 100), [0, 255, 0]);
    let c = p.color(0.0, 50);
    assert_eq!(c, [255, 255, 255]);
    let c = p.color(0.5, 50);
    assert_eq!(c, color_scaled(0.5));
}

/// HUD_PREVIEW=<out.rgba> HUD_GAME=<game root>: draw every window at 2x onto a 1920x1080 frame (raw RGBA,
/// premultiplied composite over a dim background) to check art and layout without the game running.
#[test]
fn preview_frame() {
    let (Ok(out), Ok(root)) = (std::env::var("HUD_PREVIEW"), std::env::var("HUD_GAME")) else {
        return;
    };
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
    hud.true_north = Some(0);
    let mut inv = PlayerInventory::default();
    let mut add =
        |assets: &mut RuntimeAssets, class: &str, kind: ItemKind, count: u32, slot: usize| {
            let d = assets.classes.defaults(class);
            let st = |n: &str| match find(&d, n) {
                Some(Value::Str(s)) => s.clone(),
                _ => String::new(),
            };
            let icon = match find(&d, "Icon") {
                Some(Value::Path(p)) => Some(p.clone()),
                _ => None,
            };
            let def = imsim_core::inventory::ItemDef {
                class: class.into(),
                name: st("ItemName"),
                belt_name: st("beltDescription"),
                icon,
                kind,
                ..Default::default()
            };
            inv.0.items.push(imsim_core::inventory::Item {
                def,
                count,
                pos: None,
                uid: 0,
                data: Vec::new(),
                rotated: false,
            });
            inv.0.belt[slot] = Some(inv.0.items.len() - 1);
        };
    add(&mut assets, "WeaponPistol", ItemKind::Weapon, 1, 1);
    add(&mut assets, "WeaponProd", ItemKind::Weapon, 1, 2);
    add(
        &mut assets,
        "MedKit",
        ItemKind::Pickup { max_copies: 15 },
        3,
        3,
    );
    add(&mut assets, "WeaponLAM", ItemKind::Weapon, 1, 4);
    add(
        &mut assets,
        "Lockpick",
        ItemKind::Pickup { max_copies: 20 },
        2,
        5,
    );
    inv.0.ammo.push(("Ammo10mm".into(), 10));
    inv.0.ammo.push(("AmmoLAM".into(), 3));
    let snap = Snapshot {
        parts: [100, 80, 55, 30, 5, 0],
        energy: 70.0,
        // HUD_PREVIEW_STAMINA=1: the sprint stamina bar in the breath bar's place.
        breath: if env_on!("HUD_PREVIEW_STAMINA") { None } else { Some(0.6) },
        stamina: env_on!("HUD_PREVIEW_STAMINA").then_some(0.45),
        yaw: 3000,
        held: Some(HeldView {
            class: "WeaponPistol".into(),
            ammo_class: Some("Ammo10mm".into()),
            reload_count: 6,
            loaded: 4,
            ..Default::default()
        }),
        augs: vec![
            (
                5,
                "DeusExUI.UserInterface.AugIconDefense_Small".into(),
                false,
            ),
            (
                7,
                "DeusExUI.UserInterface.AugIconSpeedJump_Small".into(),
                true,
            ),
            (12, "DeusExUI.UserInterface.AugIconLight_Small".into(), true),
        ],
        items: vec![("TechGoggles".into(), 0.6)],
        ..Default::default()
    };
    let tiny = hud.font(&mut assets, "FontTiny");
    assert!(tiny.is_some(), "FontTiny");
    let log_font = hud.font(&mut assets, "FontMenuSmall_DS");
    hud.add_log("You picked up the Medkit");
    hud.add_log("Healed 30 points\nThis is a much longer message that should wrap round onto a second line of the message log box at the top of the screen");
    hud.add_damage("Shot", glam::DVec3::new(-5.0, 10.0, 0.0));
    hud.add_damage("Radiation", glam::DVec3::ZERO);
    hud.damage[6].age = 0.5;
    for cl in ["WeaponCombatKnife", "Ammo10mm", "Credits"] {
        let icon = hud.path_default(&mut assets, cl, "Icon");
        let label = hud
            .str_default(&mut assets, cl, "beltDescription")
            .unwrap_or_default();
        hud.received.push((icon, label));
    }
    // HUD_PREVIEW_HD=1: the HD Interface.
    crate::uicanvas::set_hd(env_on!("HUD_PREVIEW_HD"));
    let (fw, fh, s) = (1920i32, 1080i32, 2i32);
    let (sw, sh) = (fw / s, fh / s);
    let mut frame = vec![[0.16f32, 0.18, 0.2]; (fw * fh) as usize];
    let log_w = sw - 84 - 40;
    let lines = wrap_log(log_font.as_ref().unwrap(), &hud.log, log_w - 72);
    let log_h =
        (LOG_TOP + 11 * lines.len().max(LOG_LINES) as i32 + LOG_MARGIN).max(LOG_MIN_HEIGHT);
    for w in Win::ALL {
        let (mut ww, mut wh) = w.size();
        let (x, y) = match w {
            Win::Hit => (0, 0),
            Win::Compass => (0, 110),
            Win::Ammo => (0, sh - wh),
            Win::Belt => (sw - ww, sh - wh),
            Win::Log => {
                (ww, wh) = (log_w, log_h);
                (104, 10)
            }
            Win::Damage => (0, 150),
            Win::Active => {
                (ww, wh) = active_size(&snap, sh - 69);
                (sw - ww, 0)
            }
            Win::Received => {
                let (h, sm) = (
                    hud.font(&mut assets, "FontMenuHeaders_DS").unwrap(),
                    hud.font(&mut assets, "FontMenuSmall_DS").unwrap(),
                );
                (ww, wh) = received_size(&h, &sm, &hud.received);
                (sw / 2 - ww / 2, sh / 2 + 20)
            }
            _ => continue,
        };
        let mut c = Canvas::new(ww, wh, s);
        match w {
            Win::Hit => draw_hit(&mut hud, &mut assets, &mut c, tiny.as_deref(), &snap, 0.0),
            Win::Compass => draw_compass(&mut hud, &mut assets, &mut c, &snap),
            Win::Ammo => draw_ammo(&mut hud, &mut assets, &mut c, tiny.as_deref(), &snap, &inv),
            Win::Belt => draw_belt(&mut hud, &mut assets, &mut c, tiny.as_deref(), &snap, &inv),
            Win::Log => draw_log(&mut hud, &mut assets, &mut c, log_font.as_deref(), &lines),
            Win::Damage => draw_damage(&mut hud, &mut assets, &mut c),
            Win::Received => {
                let (h, sm) = (
                    hud.font(&mut assets, "FontMenuHeaders_DS").unwrap(),
                    hud.font(&mut assets, "FontMenuSmall_DS").unwrap(),
                );
                draw_received(&mut hud, &mut assets, &mut c, &h, &sm);
            }
            Win::Active => draw_active(
                &mut hud,
                &mut assets,
                &mut c,
                tiny.as_deref(),
                &snap,
                sh - 69,
            ),
            _ => {}
        }
        for py in 0..wh * s {
            for px in 0..ww * s {
                let p = c.px[(py * ww * s + px) as usize];
                let f = &mut frame[((y * s + py) * fw + x * s + px) as usize];
                for k in 0..3 {
                    f[k] = (p[k] + f[k] * (1.0 - p[3])).min(1.0);
                }
            }
        }
    }
    let bytes: Vec<u8> = frame
        .iter()
        .flat_map(|p| {
            [
                (p[0] * 255.0) as u8,
                (p[1] * 255.0) as u8,
                (p[2] * 255.0) as u8,
                255,
            ]
        })
        .collect();
    std::fs::write(out, bytes).unwrap();
}
