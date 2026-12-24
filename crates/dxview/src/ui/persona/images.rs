//! Images and the notes pinned on them.

use super::*;

pub(super) fn image_notes(class: &str) -> Vec<crate::consys::ImageNote> {
    crate::consys::lock().as_ref().and_then(|s| s.image_notes.get(class).cloned()).unwrap_or_default()
}

pub(super) fn image_note_text(class: &str, k: usize) -> Option<String> {
    crate::consys::lock().as_ref().and_then(|s| s.image_notes.get(class).and_then(|v| v.get(k)).map(|n| n.text.clone()))
}

pub(super) fn set_image_note_text(class: &str, k: usize, t: String) {
    if let Some(st) = crate::consys::lock().as_mut() {
        if let Some(n) = st.image_notes.get_mut(class).and_then(|v| v.get_mut(k)) {
            n.text = t;
        }
    }
}

/// DataVaultImage.DeleteNote.
pub(super) fn delete_image_note(class: &str, k: usize) {
    if let Some(st) = crate::consys::lock().as_mut() {
        if let Some(v) = st.image_notes.get_mut(class) {
            if k < v.len() {
                v.remove(k);
            }
        }
    }
}

/// A note's box on the image: (x, y, w, h) image-relative (PersonaImageNoteWindow: text margins 2, sized to it).
pub(super) fn image_note_box(f: &crate::uicanvas::UiFont, n: &crate::consys::ImageNote) -> (i32, i32, i32, i32) {
    let lines: Vec<&str> = n.text.split('\n').collect();
    let w = lines.iter().map(|l| f.width(l)).max().unwrap_or(0).max(4) + 4 + 1;
    (n.x, n.y, w, lines.len().max(1) as i32 * f.height + 4)
}

// ------------------------------------------------------------------------------------------------ images

pub(super) fn images() -> Vec<String> {
    crate::consys::lock()
        .as_ref()
        .map(|s| s.images.clone())
        .unwrap_or_default()
}

pub(super) const IMG_LIST: (i32, i32, i32, i32) = (417, 21, 184, 398);

/// The note boxes drawn last on the Images screen: (image class, note index, box image-relative).
pub(super) static IMG_NOTE_BOXES: std::sync::Mutex<Vec<(String, usize, (i32, i32, i32, i32))>> = std::sync::Mutex::new(Vec::new());

pub(super) fn images_hits(
    _ui: &PersonaUi,
    cx: i32,
    cy: i32,
    hits: &mut Vec<(PB, (i32, i32, i32, i32), bool)>,
) {
    let n = images().len() as i32;
    for i in 0..n.min(IMG_LIST.3 / CON_ROW_H) {
        hits.push((
            PB::ImageRow(i as usize),
            (
                cx + IMG_LIST.0,
                cy + IMG_LIST.1 + i * CON_ROW_H,
                IMG_LIST.2,
                CON_ROW_H,
            ),
            true,
        ));
    }
    // PersonaScreenImages.EnableButtons: Add Note with an image up, Delete Note with a note focused.
    hits.push((PB::AddNote, (cx + 10, cy + 422, 129, 16), _ui.image_sel.is_some()));
    hits.push((PB::DeleteNote, (cx + 140, cy + 422, 129, 16), _ui.edit_img.is_some()));
    if let Some(cl) = _ui.image_sel.and_then(|i| images().get(i).cloned()) {
        let (ix, iy) = (cx + 15, cy + 20);
        if _ui.img_mode == 1 {
            hits.push((PB::ImageArea, (ix, iy, 400, 400), true));
        }
        if !_ui.hide_image_notes {
            for (k, b) in IMG_NOTE_BOXES.lock().map(|v| v.clone()).unwrap_or_default().into_iter().enumerate() {
                if b.0 == cl {
                    hits.push((PB::ImageNote(b.1), (ix + b.2 .0, iy + b.2 .1, b.2 .2, b.2 .3), true));
                }
                let _ = k;
            }
        }
    }
    hits.push((
        PB::ShowImageNotes,
        (cx + 617 - 203 - 100, cy + 424, 100, 14),
        true,
    ));
}

pub(super) fn draw_images(
    c: &mut Canvas,
    ctx: &mut Ctx,
    ui: &mut PersonaUi,
    cx: i32,
    cy: i32,
    state: &dyn Fn(PB) -> usize,
) -> i32 {
    let f = ctx.fonts;
    let list = images();
    let desc = |ctx: &mut Ctx, cl: &str| {
        let d = ctx.assets.classes.defaults(cl);
        match at(&d, "imageDescription", 0) {
            Some(Value::Str(s)) => s.clone(),
            _ => cl.to_string(),
        }
    };
    // PersonaImageWindow (400 x 400 at 15, 20).
    let (ix, iy) = (cx + 15, cy + 20);
    match ui.image_sel.and_then(|i| list.get(i)).cloned() {
        Some(cl) => {
            let d = ctx.assets.classes.defaults(&cl);
            for (k, (x, y, w, h)) in [
                (0, 0, 256, 256),
                (256, 0, 144, 256),
                (0, 256, 256, 144),
                (256, 256, 144, 144),
            ]
            .into_iter()
            .enumerate()
            {
                if let Some(Value::Path(p)) = at(&d, "imageTextures", k as u32) {
                    if let Some(t) = ctx.hud.tex(ctx.assets, p) {
                        c.texture(ix + x, iy + y, w, h, 0, 0, &t, Style::Normal, WHITE);
                    }
                }
            }
            // The notes (PersonaImageNoteWindow): NoteEditBackground modulated, FontMenuSmall, the focused one
            // white with its selection and insertion point.
            let mut boxes = Vec::new();
            if !ui.hide_image_notes {
                let bg = ctx.hud.ui(ctx.assets, "NoteEditBackground");
                for (k, n) in image_notes(&cl).iter().enumerate() {
                    let (bx, by, bw, bh) = image_note_box(&f.small, n);
                    let (bx, by) = (ix + bx, iy + by);
                    boxes.push((cl.clone(), k, (bx - ix, by - iy, bw, bh)));
                    match &bg {
                        Some(t) => c.texture(bx, by, bw, bh, 0, 0, t, Style::Modulated, [32, 32, 32]),
                        None => c.fill(bx, by, bw, bh, Style::Normal, [32, 32, 32]),
                    }
                    let focused = ui.edit_img.as_ref().is_some_and(|(c2, k2)| *c2 == cl && *k2 == k);
                    let col = if focused { WHITE } else { [0, 200, 200] };
                    let chars: Vec<char> = n.text.chars().collect();
                    let ed = ui.edit.filter(|_| focused);
                    let sel = ed.and_then(|e| e.anchor.filter(|a| *a != e.cursor).map(|a| (a.min(e.cursor), a.max(e.cursor))));
                    let mut start = 0;
                    for (li, line) in n.text.split('\n').enumerate() {
                        let len = line.chars().count();
                        let ly = by + 2 + li as i32 * f.small.height;
                        if let Some((a, b)) = sel {
                            let (a, b) = (a.clamp(start, start + len), b.clamp(start, start + len));
                            if b > a {
                                let x0 = x_of(&f.small, &chars, start, a);
                                let x1 = x_of(&f.small, &chars, start, b);
                                c.fill(bx + 2 + x0, ly, x1 - x0, f.small.height, Style::Normal, WHITE);
                            }
                        }
                        // Selected text in the background colour over the white.
                        let mut x = bx + 2;
                        for (ci, ch) in line.chars().enumerate() {
                            let one = ch.to_string();
                            let inside_sel = sel.is_some_and(|(a, b)| start + ci >= a && start + ci < b);
                            c.text(&f.small, x, ly, 40, f.small.height, HAlign::Left, VAlign::Top, if inside_sel { [32, 32, 32] } else { col }, &one);
                            x += f.small.width(&one);
                        }
                        if let Some(e) = ed {
                            if e.cursor >= start && e.cursor <= start + len && (e.blink % 1.0) < 0.5 {
                                let cxp = x_of(&f.small, &chars, start, e.cursor);
                                c.fill(bx + 2 + cxp, ly, 1, f.small.height, Style::Normal, WHITE);
                            }
                        }
                        start += len + 1;
                    }
                }
            }
            if let Ok(mut g) = IMG_NOTE_BOXES.lock() {
                *g = boxes;
            }
            let title = desc(ctx, &cl);
            c.text(
                &f.headers,
                cx + 214,
                cy + 6,
                200,
                f.headers.height,
                HAlign::Right,
                VAlign::Center,
                crate::menuui::h_col(7),
                &title,
            );
        }
        None => {
            let s = s_default(
                ctx,
                "PersonaImageWindow",
                "strNoImages",
                "No Images Available",
            );
            c.text(
                &f.headers,
                ix,
                iy,
                400,
                400,
                HAlign::Center,
                VAlign::Center,
                WHITE,
                &s,
            );
        }
    }
    // The list: description, and the "new" mark until the screen is left after viewing it.
    let wing = ctx.hud.font(ctx.assets, "FontHUDWingDings");
    let (lx, ly, lw, lh) = (cx + IMG_LIST.0, cy + IMG_LIST.1, IMG_LIST.2, IMG_LIST.3);
    c.set_clip(Some((lx, ly, lw, lh)));
    for (i, cl) in list.iter().enumerate() {
        let y = ly + i as i32 * CON_ROW_H;
        let sel = ui.image_sel == Some(i);
        if sel {
            c.fill(lx, y, lw, CON_ROW_H, Style::Normal, [128, 128, 128]);
        }
        let col = if sel { WHITE } else { crate::menuui::h_col(9) };
        let d = desc(ctx, cl);
        c.text(
            &f.small,
            lx + 2,
            y,
            148,
            CON_ROW_H,
            HAlign::Left,
            VAlign::Center,
            col,
            &d,
        );
        if !ui.seen_images.contains(cl) {
            if let Some(w) = &wing {
                c.text(
                    w,
                    lx + 150,
                    y,
                    34,
                    CON_ROW_H,
                    HAlign::Center,
                    VAlign::Center,
                    col,
                    "C",
                );
            }
        }
    }
    c.set_clip(None);
    let add = s_default(
        ctx,
        "PersonaScreenImages",
        "AddNoteButtonLabel",
        "Add |&Note",
    );
    let del = s_default(
        ctx,
        "PersonaScreenImages",
        "DeleteNoteButtonLabel",
        "|&Delete Note",
    );
    draw_button(
        c,
        ctx.hud,
        ctx.assets,
        &f.headers,
        cx + 10,
        cy + 422,
        129,
        &add,
        state(PB::AddNote),
        true,
    );
    draw_button(
        c,
        ctx.hud,
        ctx.assets,
        &f.headers,
        cx + 140,
        cy + 422,
        129,
        &del,
        state(PB::DeleteNote),
        true,
    );
    let show = s_default(ctx, "PersonaScreenImages", "ShowNotesLabel", "Show N|&otes");
    let r = checkbox_rect(f, cx, 617, 203, cy + 424, &show);
    let has = ui.image_sel.is_some();
    draw_checkbox(c, ctx, r, &show, !ui.hide_image_notes, has);
    // PersonaImageNewLegendLabel: "C = New Image", right-aligned 13 from the edge.
    let leg = s_default(
        ctx,
        "PersonaImageNewLegendLabel",
        "NewLegendLabel",
        " = New Image",
    );
    if let Some(w) = &wing {
        let tw = f.headers.width(&leg);
        let ww = w.width("C");
        let x = cx + 617 - 13 - tw - ww;
        c.text(
            w,
            x,
            cy + 424,
            ww,
            14,
            HAlign::Left,
            VAlign::Center,
            crate::menuui::h_col(8),
            "C",
        );
        c.text(
            &f.headers,
            x + ww,
            cy + 424,
            tw,
            14,
            HAlign::Left,
            VAlign::Center,
            crate::menuui::h_col(8),
            &leg,
        );
    }
    0
}
