use super::*;

/// PERSONA_PREVIEW=<dir> HUD_GAME=<game root> cargo test -p dxview preview_persona: writes screen_N.rgba
/// (640 x 480 at 2x = 1280 x 960) for the health, augmentations, skills and logs screens.
#[test]
fn preview_persona() {
    let (Ok(out), Ok(root)) = (std::env::var("PERSONA_PREVIEW"), std::env::var("HUD_GAME"))
    else {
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
    let built = abilities::build(&mut assets.classes);
    *abilities::lock() = Some(built);
    abilities::give_aug(&mut assets.classes, "AugSpeed", false);
    abilities::give_aug(&mut assets.classes, "AugHealing", false);
    abilities::give_aug(&mut assets.classes, "AugBallistic", false);
    let mut hud = ClassicHud::default();
    let mut inv = PlayerInventory::default();
    for (c, n) in [
        ("MedKit", 3),
        ("BioelectricCell", 2),
        ("AugmentationUpgradeCannister", 1),
    ] {
        let d = assets.classes.defaults(c);
        let def = crate::pickups::item_def(c, &d);
        inv.0.pick_up(&def, n);
    }
    let mut ph = PlayerHealth::default();
    ph.parts = [60.0, 85.0, 100.0, 40.0, 100.0, 70.0];
    ph.energy = 64.0;
    log_message("You picked up the Medkit");
    log_message("Light activated");
    let get = |hud: &mut ClassicHud, a: &mut RuntimeAssets, n: &str| hud.font(a, n).unwrap();
    let fonts = Fonts {
        headers: get(&mut hud, &mut assets, "FontMenuHeaders"),
        small: get(&mut hud, &mut assets, "FontMenuSmall"),
        small_ds: get(&mut hud, &mut assets, "FontMenuSmall_DS"),
        tiny: get(&mut hud, &mut assets, "FontTiny"),
    };
    let lay = crate::inventory_screen::layout(&fonts);
    use crate::consys::{Goal, History};
    let g = |n: &str, t: &str, p: bool, c: bool| Goal {
        name: n.into(),
        text: t.into(),
        primary: p,
        completed: c,
    };
    crate::consys::install_test_state(
        &mut assets.classes,
        vec![
            g("DefeatNSFCommandCenter", "The NSF seem to be directing the attack from the Statue.  Get inside and locate the threat.", true, false),
            g("RescueAgent", "One of UNATCO's top agents is being held inside the Statue.  Break him out, and he'll back you up against the NSF.", false, false),
            g("MeetFilben", "Meet UNATCO informant Harley Filben at the North Docks.  He has a key to the Statue doors.", false, true),
        ],
        vec!["The code to the security door is 1234.".into(), "Harley Filben responds to the code-phrase \"iron and copper.\"".into()],
        vec![
            History { owner: "Paul Denton".into(), location: "NYC - Liberty Island".into(), description: String::new(), infolink: false, lines: vec![("JC Denton".into(), "Paul!  I thought you were in Hong Kong.".into()), ("Paul Denton".into(), "Welcome to the Coalition, JC... I might as well start using your codename.  Think I'd miss my brother's first day?".into())] },
            History { owner: "Alex Jacobson".into(), location: "NYC - Liberty Island".into(), description: String::new(), infolink: true, lines: vec![("Alex Jacobson".into(), "Heads up, JC.  Your brother Paul is on his way to meet you at the dock.".into())] },
        ],
        vec!["Image01_LibertyIsland".into()],
    );
    if let Some(st) = crate::consys::lock().as_mut() {
        st.image_notes.insert(
            "Image01_LibertyIsland".into(),
            vec![crate::consys::ImageNote { x: 150, y: 120, text: "NSF inside the statue".into() }],
        );
    }
    {
        let d = assets.classes.defaults("AugmentationCannister");
        let def = crate::pickups::item_def("AugmentationCannister", &d);
        let _ = crate::augcan::add(&mut inv, &def, ["AugSpeed".into(), "AugStealth".into()]);
        let _ = crate::augcan::add(&mut inv, &def, ["AugAqualung".into(), "AugEnviro".into()]);
    }
    // A character with a few achievements (two spoilers left locked) for the achievements screen.
    let saves = std::env::temp_dir().join(format!("dxpersona-{}", std::process::id()));
    std::env::set_var("DXVIEW_SAVE_DIR", &saves);
    let _ = std::fs::create_dir_all(saves.join("Characters/Prev-1"));
    let _ = std::fs::write(saves.join("Characters/Prev-1/achievements.txt"), "format=2\nname=Prev\nlady=1793404800\nlebedev=1793405000\n");
    let _ = std::fs::write(saves.join("achievements_global.txt"), "helios=1793406000;Somebody Else\n");
    crate::travel::set_session(crate::travel::NewGame { char_id: "Prev-1".into(), name: "Prev".into(), ..Default::default() });
    crate::achievements::character_changed();
    let medbot = |remaining: f32| BotView { med: true, remaining, refresh: 60.0, amount: 300.0 };
    for (screen, bot, name) in [
        (SCREEN_HEALTH, None, "health"),
        (SCREEN_AUGS, None, "augs"),
        (SCREEN_SKILLS, None, "skills"),
        (SCREEN_SKILLS, None, "skills_perks"),
        (SCREEN_SKILLS, None, "skills_general"),
        (SCREEN_LOGS, None, "logs"),
        (SCREEN_GOALS, None, "goals"),
        (SCREEN_CONVERSATIONS, None, "cons"),
        (SCREEN_IMAGES, None, "images"),
        (SCREEN_HEALTH, Some(medbot(23.0)), "medbot_health"),
        (SCREEN_AUGS, Some(medbot(0.0)), "medbot_augs"),
        (SCREEN_RECHARGE, Some(BotView { med: false, remaining: 0.0, refresh: 60.0, amount: 75.0 }), "repairbot"),
        (SCREEN_GOALS, None, "goals_edit"),
        (SCREEN_GOALS, None, "goals_select"),
        (SCREEN_GOALS, None, "goals_delete"),
        (SCREEN_ACHIEVEMENTS, None, "achievements"),
        (SCREEN_CONVERSATIONS, None, "cons_many"),
        (SCREEN_IMAGES, None, "images_edit"),
    ] {
        if name == "cons_many" {
            if let Some(st) = crate::consys::lock().as_mut() {
                for i in 0..14 {
                    st.history.push(History { owner: format!("Person {i}"), location: "NYC - Battery Park".into(), description: String::new(), infolink: i % 2 == 0, lines: vec![("JC Denton".into(), "Hello.".into())] });
                }
            }
        }
        let mut ui = PersonaUi::default();
        ui.show_completed = true;
        ui.note_sel = Some(1);
        ui.con_sel = Some(0);
        ui.image_sel = Some(0);
        ui.aug_sel = Some(0);
        ui.health_sel = Some(3);
        if name.starts_with("skills_") {
            crate::settings::set("Perks", 1.0);
            ui.skill_sel = Some(3);
            ui.set_perk_mode(if name == "skills_perks" { 1 } else { 2 });
        }
        let mut ctx = Ctx {
            hud: &mut hud,
            assets: &mut assets,
            fonts: &fonts,
            lay: &lay,
            inv: &mut inv,
            ph: &mut ph,
            bot,
        };
        if name == "medbot_augs" {
            select_can_aug(&mut ui, &mut ctx, 0, 0);
        }
        use bevy::input::keyboard::KeyCode as K;
        let mut typed: Vec<(K, Option<String>)> = Vec::new();
        match name {
            "goals_edit" | "goals_select" => {
                // Add Note (the default text selected), then type over it.
                screen_action(SCREEN_GOALS, &mut ui, &mut ctx, PB::AddNote);
                if name == "goals_edit" {
                    for ch in "Gunther's cell: the laser grid switch is behind the crates. Remember to\\ grab the medkit".chars() {
                        typed.push((K::KeyA, Some(ch.to_string())));
                    }
                    typed.push((K::Enter, None));
                    for ch in "Code 0451".chars() {
                        typed.push((K::KeyA, Some(ch.to_string())));
                    }
                    typed.push((K::ArrowLeft, None));
                    typed.push((K::ArrowLeft, None));
                }
            }
            "goals_delete" => {
                ui.note_sel = Some(0);
                screen_action(SCREEN_GOALS, &mut ui, &mut ctx, PB::DeleteNote);
            }
            "images_edit" => {
                // Add Note, a click on the image, then typing over "New Note".
                screen_action(SCREEN_IMAGES, &mut ui, &mut ctx, PB::AddNote);
                let (cx, cy, _, _) = client_rect(&mut ctx, SCREEN_IMAGES);
                ui.last_mouse = (cx + 15 + 60, cy + 20 + 300);
                screen_action(SCREEN_IMAGES, &mut ui, &mut ctx, PB::ImageArea);
                for ch in "Dock exit".chars() {
                    typed.push((K::KeyA, Some(ch.to_string())));
                }
            }
            _ => {}
        }
        let inp = Input {
            mouse: (-100, -100),
            down: false,
            up: false,
            wheel: 0.0,
            dt: 0.0,
            up_key: false,
            down_key: false,
            left_key: false,
            right_key: false,
            enter: false,
            fkey: None,
            typed,
            ctrl: false,
            shift: false,
        };
        let (c, _) = page(screen, &mut ui, &mut ctx, &inp, 2);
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
        std::fs::write(format!("{out}/screen_{name}.rgba"), bytes).unwrap();
    }
}
