//! Each screen's drawing and actions, passed on.

use super::*;

/// Take one of `class` out of the inventory (UseOnce).
pub(super) fn use_once(inv: &mut PlayerInventory, class: &str) {
    if let Some(i) = inv
        .0
        .items
        .iter()
        .position(|i| i.def.class.eq_ignore_ascii_case(class))
    {
        if inv.0.items[i].count > 1 {
            inv.0.items[i].count -= 1;
        } else {
            inv.0.remove(i);
        }
    }
}

/// One frame of a persona screen: input, then drawing.
pub fn page(
    screen: usize,
    ui: &mut PersonaUi,
    ctx: &mut Ctx,
    inp: &Input,
    s: i32,
) -> (Canvas, Option<Act>) {
    if ui.last_screen == SCREEN_IMAGES && screen != SCREEN_IMAGES {
        left_screen(ui);
    }
    ui.last_screen = screen;
    ui.last_mouse = inp.mouse;
    ui.clock += inp.dt;
    ui.view = None;
    ui.overlay = None;
    ui.figure = None;
    if let Some(ed) = ui.edit.as_mut() {
        ed.blink += inp.dt;
    }
    if screen != SCREEN_IMAGES {
        ui.edit_img = None;
        ui.img_mode = 0;
    }
    if screen != SCREEN_GOALS && ui.edit_img.is_none() {
        ui.edit = None;
        ui.asking_delete = false;
    }
    ui.status_t += inp.dt;
    if ui.status_t > 5.0 {
        ui.status.clear();
    }
    if screen == SCREEN_RECHARGE {
        return recharge_page(ui, ctx, inp, s);
    }
    let mut hits = if med(ctx) {
        let mut v: Vec<(PB, (i32, i32, i32, i32), bool)> = med_nav(ctx)
            .into_iter()
            .map(|(sc, x, w, _)| (PB::Nav(sc), (x, 8, w, 16), true))
            .collect();
        v.push((PB::Exit, (ctx.lay.exit.0, 8, ctx.lay.exit.1, 16), true));
        v
    } else {
        nav_hits(ctx.lay)
    };
    let (cx, cy, _, _) = client_rect(ctx, screen);
    // Screen-specific widgets.
    match screen {
        SCREEN_SKILLS => skills_hits(ctx, ui, cx, cy, &mut hits),
        SCREEN_AUGS if med(ctx) => med_augs_hits(ctx, ui, cx, cy, &mut hits),
        SCREEN_AUGS => augs_hits(ctx, ui, cx, cy, &mut hits),
        SCREEN_HEALTH => health_hits(ctx, ui.trauma, cx, cy, &mut hits),
        SCREEN_LOGS => {
            hits.push((PB::ClearLog, (cx + 10, cy + 384, 90, 16), true));
            hits.push((PB::Achievements, (cx + 104, cy + 384, 112, 16), true));
        }
        SCREEN_ACHIEVEMENTS => {
            hits.push((PB::BackLogs, (cx + 10, cy + 384, 90, 16), true));
            // Controller: every row in view (and the one half in view at either edge) is a snap target, and the row
            // the pad's cursor lands on scrolls fully into view - the D-pad walks down the list.
            const ROW: i32 = 46;
            let (lx, ly, lw, lh) = (cx + 14, cy + 30, 400, 346);
            if let Some(m) = crate::snap::page_map() {
                let rows = (0..crate::achievements::LIST.len() as i32).filter_map(|i| {
                    let ry = ly + i * ROW - ui.scroll;
                    let (top, bot) = (ry.max(ly), (ry + ROW).min(ly + lh));
                    (bot - top >= 6).then_some((lx, top, lw, bot - top))
                });
                crate::snap::offer(crate::snap::LAYER_PERSONA, m, rows.collect::<Vec<_>>());
            }
            if crate::gamepad::pad_in_use() && inside(inp.mouse, (lx, ly, lw, lh)) {
                let i = (inp.mouse.1 - ly + ui.scroll) / ROW;
                let ry = ly + i * ROW - ui.scroll;
                let max = (crate::achievements::LIST.len() as i32 * ROW - lh).max(0);
                if ry < ly {
                    ui.scroll = (i * ROW).clamp(0, max);
                } else if ry + ROW > ly + lh {
                    ui.scroll = (i * ROW + ROW - lh).clamp(0, max);
                }
            }
        }
        SCREEN_GOALS => {
            goals_hits(ui, ctx.fonts, cx, cy, &mut hits);
            if ui.asking_delete {
                // The MenuUIMessageBoxWindow (menus.rs) has the input; only its answer matters here.
                hits.clear();
                if let Some(yes) = crate::menus::take_box_answer() {
                    screen_action(screen, ui, ctx, if yes { PB::DeleteYes } else { PB::DeleteNo });
                }
            }
        }
        SCREEN_CONVERSATIONS => cons_hits(ui, cx, cy, &mut hits),
        SCREEN_IMAGES => images_hits(ui, cx, cy, &mut hits),
        SCREEN_OUTFITS => outfits_hits(ui, ctx, cx, cy, &mut hits),
        _ => {}
    }
    bar_hits(ui, &mut hits);
    if let Some(m) = crate::snap::page_map() {
        crate::snap::offer(crate::snap::LAYER_PERSONA, m, hits.iter().filter(|h| h.2).map(|h| h.1));
    }
    let hover = hits
        .iter()
        .rev()
        .find(|h| inside(inp.mouse, h.1))
        .map(|h| h.0);
    let enabled = |b: PB| hits.iter().find(|h| h.0 == b).is_some_and(|h| h.2);
    let mut act = None;
    let mut pressed_now: Option<PB> = None;
    if inp.down {
        if let Some(b) = hover {
            ui.pressed = Some(b);
            // Selection buttons act on press (PersonaItemButton / skill buttons select at once).
            if matches!(b, PB::Skill(_) | PB::Aug(_) | PB::Part(_) | PB::CanAug(..) | PB::Note(_) | PB::OutfitRow(_)) {
                pressed_now = Some(b);
            }
        }
    }
    if inp.up {
        if let Some(b) = ui.pressed.take() {
            if hover == Some(b)
                && !matches!(b, PB::Skill(_) | PB::Aug(_) | PB::Part(_) | PB::CanAug(..) | PB::Note(_) | PB::OutfitRow(_))
                && enabled(b)
            {
                pressed_now = Some(b);
            }
        }
    }
    if let Some(b) = pressed_now {
        if !matches!(b, PB::Note(_)) {
            crate::sound::play_player("DeusExSounds.UserInterface.Menu_Press", 0.25, 0.0);
        }
        match b {
            PB::Exit => act = Some(Act::Exit),
            PB::Nav(i) if i != screen => act = Some(Act::Nav(i)),
            PB::NavArrow(k) => crate::inventory_screen::nav_scroll(if k == 0 { -1 } else { 1 }),
            _ => act = screen_action(screen, ui, ctx, b),
        }
    }
    // Left / Right: the previous / next persona screen (nav bar order; a crowded bar scrolls to follow).
    if act.is_none() && !med(ctx) && ui.edit.is_none() && !ui.asking_delete && (inp.left_key || inp.right_key) {
        if let Some(n) = crate::inventory_screen::nav_step(screen, if inp.left_key { -1 } else { 1 }) {
            crate::sound::play_player("DeusExSounds.UserInterface.Menu_Press", 0.25, 0.0);
            act = Some(Act::Nav(n));
        }
    }
    bar_input(ui, inp, if screen == SCREEN_ACHIEVEMENTS { 23 } else { ctx.fonts.small.height });
    if inp.wheel != 0.0 {
        let step = if screen == SCREEN_ACHIEVEMENTS { 23 } else { ctx.fonts.small.height };
        // Over the conversation list the wheel scrolls the list, elsewhere the screen's text.
        let on_list = screen == SCREEN_CONVERSATIONS && inside(inp.mouse, (cx + CON_LIST.0, cy + CON_LIST.1, CON_LIST.2, CON_LIST.3));
        let s = if on_list { &mut ui.con_scroll } else { &mut ui.scroll };
        *s -= (inp.wheel * step as f32) as i32;
    }
    // Keys.
    match screen {
        SCREEN_GOALS => {
            if ui.asking_delete {
                // Keys go to the message box.
            } else if ui.search_focus {
                use bevy::input::keyboard::KeyCode as K;
                for (k, t) in &inp.typed {
                    match k {
                        K::Enter | K::NumpadEnter => {
                            ui.search_applied = ui.search.clone();
                            ui.search_focus = false;
                            ui.note_sel = None;
                            ui.edit = None;
                            ui.scroll = 0;
                        }
                        K::Escape => ui.search_focus = false,
                        K::Backspace => {
                            ui.search.pop();
                        }
                        _ => {
                            if let Some(t) = t {
                                for ch in t.chars().filter(|c| !c.is_control()) {
                                    if ui.search.chars().count() < 40 {
                                        ui.search.push(ch);
                                    }
                                }
                            }
                        }
                    }
                }
            } else if ui.edit.is_some() {
                edit_note_keys(ui, inp, ctx.fonts);
            }
        }
        SCREEN_IMAGES => {
            let escape = inp.typed.iter().any(|(k, _)| *k == bevy::input::keyboard::KeyCode::Escape);
            if escape && ui.img_mode == 1 {
                ui.img_mode = 0;
            } else if escape && ui.img_mode == 2 {
                // A note left as "New Note" (or emptied) is dropped; otherwise it stays.
                let new_label = s_default(ctx, "PersonaImageWindow", "NewNoteLabel", "New Note");
                if let Some((cl, k)) = ui.edit_img.clone() {
                    let t = image_note_text(&cl, k).unwrap_or_default();
                    if t == new_label || t.is_empty() {
                        delete_image_note(&cl, k);
                        ui.edit_img = None;
                    }
                }
                ui.edit = None;
                ui.img_mode = 0;
            } else if ui.edit_img.is_some() && ui.edit.is_some() {
                edit_note_keys(ui, inp, ctx.fonts);
            }
        }
        SCREEN_SKILLS => {
            let n = abilities::lock()
                .as_ref()
                .map_or(0, |a| a.skills.list.len());
            if n > 0 {
                let cur = ui.skill_sel.unwrap_or(n - 1);
                if inp.up_key {
                    ui.skill_sel = Some((cur + n - 1) % n);
                    ui.scroll = 0;
                }
                if inp.down_key {
                    ui.skill_sel = Some((cur + 1) % n);
                    ui.scroll = 0;
                }
            }
        }
        SCREEN_OUTFITS => {
            let n = crate::augmentique::list().len();
            if n > 0 {
                let cur = ui.outfit_sel.unwrap_or(0).min(n - 1);
                if inp.up_key {
                    ui.outfit_sel = Some((cur + n - 1) % n);
                }
                if inp.down_key {
                    ui.outfit_sel = Some((cur + 1) % n);
                }
                if inp.enter {
                    act = act.or(screen_action(screen, ui, ctx, PB::OutfitEquip));
                }
            }
        }
        SCREEN_AUGS if !med(ctx) => {
            if let Some(k) = inp.fkey {
                // SelectAugByKey: select the aug on that key and toggle it.
                let i = abilities::lock()
                    .as_ref()
                    .and_then(|a| a.augs.list.iter().position(|x| x.has && x.key() == Some(k)));
                if let Some(i) = i {
                    ui.aug_sel = Some(i);
                    act = act.or(screen_action(screen, ui, ctx, PB::Activate));
                }
            }
            if inp.enter {
                act = act.or(screen_action(screen, ui, ctx, PB::Activate));
            }
        }
        _ => {}
    }

    // Draw.
    let mut c = Canvas::new(SCREEN_W, SCREEN_H, s);
    let title = match screen {
        SCREEN_HEALTH => s_default(ctx, CLASSES[screen], "HealthTitleText", "Health"),
        SCREEN_AUGS => s_default(
            ctx,
            CLASSES[screen],
            "AugmentationsTitleText",
            "Augmentations",
        ),
        SCREEN_SKILLS => s_default(ctx, CLASSES[screen], "SkillsTitleText", "Skills"),
        SCREEN_GOALS => s_default(ctx, CLASSES[screen], "GoalsTitleText", "Goals"),
        SCREEN_CONVERSATIONS => s_default(
            ctx,
            CLASSES[screen],
            "ConversationsTitleText",
            "Conversations",
        ),
        SCREEN_IMAGES => s_default(ctx, CLASSES[screen], "ImagesTitleText", "Images"),
        SCREEN_ACHIEVEMENTS => "Achievements".to_string(),
        SCREEN_OUTFITS => {
            let t = crate::augmentique::text("OutfitsTitleText");
            if t.is_empty() { "Outfits".into() } else { t }
        }
        _ => s_default(ctx, CLASSES[screen], "LogsTitleText", "Logs"),
    };
    draw_base(&mut c, ctx, screen, hover, ui.pressed, &title);
    let pressed_b = ui.pressed;
    let state = |b: PB| -> usize {
        if !enabled(b) {
            3
        } else if pressed_b == Some(b) && hover == Some(b) {
            2
        } else if hover == Some(b) {
            1
        } else {
            0
        }
    };
    if let Ok(mut b) = BARS.lock() {
        b.clear();
    }
    let max_scroll = match screen {
        SCREEN_SKILLS => draw_skills(&mut c, ctx, ui, cx, cy, &state),
        SCREEN_AUGS => draw_augs(&mut c, ctx, ui, cx, cy, &state),
        SCREEN_HEALTH => draw_health(&mut c, ctx, ui, cx, cy, &state),
        SCREEN_LOGS => draw_logs(&mut c, ctx, ui, cx, cy, &state),
        SCREEN_GOALS => draw_goals(&mut c, ctx, ui, cx, cy, &state),
        SCREEN_CONVERSATIONS => draw_cons(&mut c, ctx, ui, cx, cy, &state),
        SCREEN_IMAGES => draw_images(&mut c, ctx, ui, cx, cy, &state),
        SCREEN_OUTFITS => draw_outfits(&mut c, ctx, ui, cx, cy, &state, s),
        SCREEN_ACHIEVEMENTS => draw_achievements(&mut c, ctx, ui, cx, cy, &state),
        _ => 0,
    };
    ui.scroll = ui.scroll.clamp(0, max_scroll.max(0));
    // The scroll bars the screen asked for, over it.
    let bars = BARS.lock().map(|mut b| std::mem::take(&mut *b)).unwrap_or_default();
    for b in &bars {
        let sc = *bar_scroll(ui, b.id);
        draw_bar(&mut c, ctx, b, sc, ui.pressed, hover);
    }
    ui.bars = bars;
    if crate::narrate::on() {
        let widgets: Vec<(i32, i32, i32, i32)> = hits.iter().filter(|h| !matches!(h.0, PB::ScrollTrack(_))).map(|h| h.1).collect();
        // Augmentations are pictures.
        let named = match hover {
            Some(PB::Aug(i)) if screen == SCREEN_AUGS => aug_name(i),
            Some(PB::Part(i)) if screen == SCREEN_HEALTH => Some(format!("{}, {:.0}", PART_TITLES[i].1, ctx.ph.parts[PARTS[i]].max(0.0))),
            _ => None,
        };
        crate::narrate::screen(1, &title, &c.said, &widgets, crate::narrate::rect_at(widgets.iter().copied(), inp.mouse), named, "");
    }
    (c, act)
}

pub(super) fn screen_action(screen: usize, ui: &mut PersonaUi, ctx: &mut Ctx, b: PB) -> Option<Act> {
    match b {
        PB::Achievements => return Some(Act::Nav(SCREEN_ACHIEVEMENTS)),
        PB::BackLogs => return Some(Act::Nav(SCREEN_LOGS)),
        _ => {}
    }
    if screen == SCREEN_OUTFITS {
        outfits_action(ui, b);
        return None;
    }
    if med(ctx) {
        match (screen, b) {
            (SCREEN_HEALTH, PB::HealAll) => return Some(Act::BotHeal),
            (SCREEN_AUGS, PB::CanAug(i, k)) => {
                select_can_aug(ui, ctx, i, k);
                return None;
            }
            (SCREEN_AUGS, PB::Aug(i)) => {
                // An installed aug's button just shows its info.
                ui.aug_sel = Some(i);
                ui.can_sel = None;
                ui.can_msg = None;
                ui.scroll = 0;
                return None;
            }
            (SCREEN_AUGS, PB::Install) => {
                let (i, k) = ui.can_sel.take()?;
                let class = crate::augcan::list(ctx.inv).get(i)?.get(k)?.clone();
                ui.can_msg = None;
                return Some(Act::Install(i, class));
            }
            _ => {}
        }
    }
    match (screen, b) {
        (SCREEN_SKILLS, PB::Skill(i)) => {
            if ui.skill_sel != Some(i) {
                ui.scroll = 0;
            }
            ui.skill_sel = Some(i);
            // Picking a skill while perks are shown shows that skill's perks.
            if ui.perk_mode != 0 {
                ui.perk_mode = 1;
            }
        }
        (SCREEN_SKILLS, PB::Perks) => {
            ui.perk_mode = (ui.perk_mode + 1) % 3;
            ui.scroll = 0;
        }
        (SCREEN_SKILLS, PB::PerkBuy(i)) => {
            let skill = selected_skill(ui);
            let list = crate::perks::for_skill(if ui.perk_mode == 2 { None } else { skill.as_deref() });
            if let Some(p) = list.get(i) {
                if crate::perks::purchase(p.class) {
                    for it in &mut ctx.inv.0.items {
                        it.def.inv_size = crate::perks::stripped(&it.def.class, it.def.inv_size);
                    }
                }
            }
        }
        (SCREEN_SKILLS, PB::Upgrade) => {
            let n = abilities::lock()
                .as_ref()
                .map_or(0, |a| a.skills.list.len());
            let i = ui.skill_sel.unwrap_or(n.saturating_sub(1));
            let mut g = abilities::lock();
            if let Some(a) = g.as_mut() {
                if let Some(sk) = a.skills.list.get(i).map(|s| s.def.class.clone()) {
                    if a.skills.upgrade(&sk) {
                        let name = a.skills.list[i].def.name.clone();
                        // (DeusExPlayer.BuySkillSound: each level its own.)
                        if their!("bMultiplayerSkillSounds") {
                            let s = ["Menu_OK", "Menu_Focus", "Menu_Cancel", "Menu_BuySkills"][a.skills.list[i].level.min(3)];
                            crate::sound::play_player(&format!("DeusExSounds.UserInterface.{s}"), 0.75, 0.0);
                        }
                        drop(g);
                        let lab = s_default(
                            ctx,
                            "PersonaScreenSkills",
                            "SkillUpgradedLevelLabel",
                            "%s upgraded",
                        );
                        ui.set_status(lab.replacen("%s", &name, 1));
                    }
                }
            }
        }
        (SCREEN_AUGS, PB::Aug(i)) => {
            if ui.aug_sel != Some(i) {
                ui.scroll = 0;
            }
            ui.aug_sel = Some(i);
        }
        (SCREEN_AUGS, PB::Activate) => {
            let i = ui.aug_sel?;
            let energy = ctx.ph.energy;
            let mut g = abilities::lock();
            let a = g.as_mut()?;
            let t = if a.augs.list.get(i)?.active {
                a.augs.deactivate(i)
            } else {
                a.augs.activate(i, energy)
            };
            let aug = a.augs.list[i].clone();
            drop(g);
            match t {
                imsim_core::augs::Toggle::Activated(_)
                | imsim_core::augs::Toggle::Deactivated(_) => {
                    let on = aug.active;
                    let snd = if on {
                        &aug.def.activate_sound
                    } else {
                        &aug.def.deactivate_sound
                    };
                    crate::sound::play_player(snd, 1.0, 0.0);
                }
                _ => {}
            }
        }
        (SCREEN_AUGS, PB::Upgrade) => {
            let i = ui.aug_sel?;
            if count_of(ctx.inv, "AugmentationUpgradeCannister") > 0 {
                let mut g = abilities::lock();
                let a = g.as_mut()?;
                if a.augs.upgrade(i, true) {
                    drop(g);
                    use_once(ctx.inv, "AugmentationUpgradeCannister");
                }
            }
        }
        (SCREEN_AUGS, PB::UseCell) => return Some(Act::UseItem("BioelectricCell".into())),
        (SCREEN_HEALTH, PB::Part(i)) => {
            ui.health_sel = Some(i);
            ui.trauma = None;
        }
        (SCREEN_HEALTH, PB::Status) => {
            ui.health_sel = None;
            ui.trauma = None;
            ui.scroll = 0;
        }
        (SCREEN_HEALTH, PB::Traumas) => {
            let n = crate::scripts::vitals::wounds(ctx.ph).len();
            ui.trauma = (n > 0).then(|| ui.trauma.map_or(0, |i| (i + 1) % n));
            ui.scroll = 0;
        }
        (SCREEN_HEALTH, PB::HealAll) if ui.trauma.is_some() => {
            cure(ctx, ui.trauma.unwrap_or(0));
            ui.trauma = None;
        }
        (SCREEN_HEALTH, PB::Heal(i)) => {
            let healed = heal_part(ctx, i, None, false);
            let lab = s_default(
                ctx,
                "PersonaScreenHealth",
                "PointsHealedLabel",
                "%d points healed",
            );
            ui.set_status(lab.replacen("%d", &healed.to_string(), 1));
        }
        (SCREEN_HEALTH, PB::HealAll) => {
            let healed = heal_all(ctx);
            let lab = s_default(
                ctx,
                "PersonaScreenHealth",
                "PointsHealedLabel",
                "%d points healed",
            );
            ui.set_status(lab.replacen("%d", &healed.to_string(), 1));
        }
        (SCREEN_LOGS, PB::ClearLog) => LOG.lock().unwrap_or_else(|e| e.into_inner()).clear(),
        (_, PB::ShowCompleted) => ui.show_completed = !ui.show_completed,
        // uc: tnmPersonaScreenGoals.ButtonActivated, tnmPersonaScreenGoals.PopulateNotesSearch
        (_, PB::Fullscreen) => {
            set_notes_full(!NOTES_FULL.load(std::sync::atomic::Ordering::Relaxed));
            ui.scroll = 0;
        }
        (_, PB::SearchBox) => {
            ui.search_focus = true;
            ui.edit = None;
        }
        (_, PB::Search) => {
            ui.search_applied = ui.search.clone();
            ui.search_focus = false;
            ui.note_sel = None;
            ui.edit = None;
            ui.scroll = 0;
        }
        (_, PB::Note(i)) => {
            // FocusEnteredDescendant: this note takes the keyboard; the cursor goes where it was clicked.
            ui.note_sel = Some(i);
            ui.edit = Some(NoteEdit::default());
            ui.note_click = Some((i, ui.last_mouse));
        }
        (SCREEN_IMAGES, PB::AddNote) => {
            // PersonaImageWindow.SetAddNoteMode: the next click on the image places a note.
            ui.img_mode = 1;
            ui.edit = None;
            ui.edit_img = None;
        }
        (SCREEN_IMAGES, PB::DeleteNote) => {
            if let Some((cl, k)) = ui.edit_img.take() {
                delete_image_note(&cl, k);
            }
            ui.edit = None;
            ui.img_mode = 0;
        }
        (SCREEN_IMAGES, PB::ImageArea) => {
            // MouseButtonReleased in NM_PreAdd: a "New Note" there, focused with all its text selected.
            if let Some(cl) = ui.image_sel.and_then(|i| images().get(i).cloned()) {
                let label = s_default(ctx, "PersonaImageWindow", "NewNoteLabel", "New Note");
                let (cx, cy, _, _) = client_rect(ctx, SCREEN_IMAGES);
                let (ix, iy) = (cx + 15, cy + 20);
                let (mx, my) = ui.last_mouse;
                let n = crate::consys::ImageNote { x: (mx - ix).clamp(0, 399), y: (my - iy).clamp(0, 399), text: label.clone() };
                if let Some(st) = crate::consys::lock().as_mut() {
                    // AddNote puts it first in the chain.
                    st.image_notes.entry(cl.clone()).or_default().insert(0, n);
                }
                ui.edit_img = Some((cl, 0));
                ui.edit = Some(NoteEdit { cursor: label.chars().count(), anchor: Some(0), ..Default::default() });
                ui.img_mode = 2;
            }
        }
        (SCREEN_IMAGES, PB::ImageNote(k)) => {
            // FocusEnteredDescendant: this note takes the keyboard.
            if let Some(cl) = ui.image_sel.and_then(|i| images().get(i).cloned()) {
                let n = image_note_text(&cl, k).map_or(0, |t| t.chars().count());
                ui.edit_img = Some((cl, k));
                ui.edit = Some(NoteEdit { cursor: n, ..Default::default() });
                ui.img_mode = 2;
            }
        }
        (_, PB::AddNote) => {
            // AddNote: player.AddNote(defaultNoteText, True) (the newest note goes first), its edit window gets
            // the focus with the whole default text selected, so typing replaces it.
            let t = s_default(ctx, "PersonaScreenGoals", "defaultNoteText", "New Note");
            let n = t.chars().count();
            if let Some(st) = crate::consys::lock().as_mut() {
                st.notes.insert(0, t);
            }
            ui.note_sel = Some(0);
            ui.edit = Some(NoteEdit {
                cursor: n,
                anchor: Some(0),
                ..Default::default()
            });
            ui.note_click = None;
        }
        (_, PB::PinNote) => {
            if let Some(i) = ui.note_sel {
                crate::consys::pin_note(i);
            }
        }
        (_, PB::DeleteNote) => {
            if ui.note_sel.is_some() {
                if ui.no_confirm_notes {
                    delete_selected_note(ui);
                } else {
                    // root.MessageBox(DeleteNoteTitle, DeleteNotePrompt, MB_YesNo)
                    ui.asking_delete = true;
                    let title = s_default(ctx, "PersonaScreenGoals", "DeleteNoteTitle", "Delete Note?");
                    let prompt = s_default(ctx, "PersonaScreenGoals", "DeleteNotePrompt", "Are you sure you wish to delete this note?");
                    let _ = crate::menus::take_box_answer();
                    crate::menus::open_yes_no(&title, &prompt);
                }
            }
        }
        (_, PB::DeleteYes) => {
            ui.asking_delete = false;
            delete_selected_note(ui);
        }
        (_, PB::DeleteNo) => ui.asking_delete = false,
        (_, PB::ConfirmNotes) => ui.no_confirm_notes = !ui.no_confirm_notes,
        (_, PB::ConRow(i)) => {
            ui.con_sel = Some(i);
            ui.scroll = 0;
        }
        (_, PB::ConSort(c)) => {
            ui.con_sort = match ui.con_sort {
                Some((k, r)) if k == c => Some((c, !r)),
                _ => Some((c, false)),
            };
            ui.con_sel = None;
        }
        (_, PB::ImageRow(i)) => {
            ui.image_sel = Some(i);
            ui.edit = None;
            ui.edit_img = None;
            ui.img_mode = 0;
            if let Some(cl) = images().get(i) {
                ui.viewed.insert(cl.clone());
            }
        }
        (_, PB::ShowImageNotes) => ui.hide_image_notes = !ui.hide_image_notes,
        _ => {}
    }
    None
}
