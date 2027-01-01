//! Goals and notes, and typing in them.

use super::*;

// ------------------------------------------------------------------------------------------------ goals, notes

/// PersonaCheckboxWindow: the 12 x 12 box, 6 spacing, the label in FontMenuHeaders; right-aligned `right` from the
/// client's right edge. Returns its rectangle.
pub(super) fn checkbox_rect(
    f: &Fonts,
    cx: i32,
    cw: i32,
    right: i32,
    y: i32,
    text: &str,
) -> (i32, i32, i32, i32) {
    let w = 12 + 6 + f.headers.width(&label(text));
    (cx + cw - right - w, y, w, 14)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_checkbox(
    c: &mut Canvas,
    ctx: &mut Ctx,
    r: (i32, i32, i32, i32),
    text: &str,
    on: bool,
    enabled: bool,
) {
    let tex = if on {
        "PersonaCheckBox_On"
    } else {
        "PersonaCheckBox_Off"
    };
    let col = if enabled {
        crate::menuui::h_btn(0)
    } else {
        crate::menuui::h_btn(3)
    };
    if let Some(t) = ctx.hud.ui(ctx.assets, tex) {
        c.texture(
            r.0,
            r.1 + (r.3 - 12) / 2,
            12,
            12,
            0,
            0,
            &t,
            Style::Masked,
            col,
        );
    }
    c.text(
        &ctx.fonts.headers,
        r.0 + 18,
        r.1,
        r.2 - 18,
        r.3,
        HAlign::Left,
        VAlign::Center,
        col,
        &label(text),
    );
}

/// Goals and notes as the screen lays them out: (goal rows: header?, completed, bullet, lines), note boxes.
pub(super) fn goal_rows(f: &Fonts, show_completed: bool) -> Vec<(bool, bool, bool, Vec<String>)> {
    let g = crate::consys::lock();
    let goals: Vec<crate::consys::Goal> = g.as_ref().map(|s| s.goals.clone()).unwrap_or_default();
    drop(g);
    let mut rows = Vec::new();
    for (primary, header) in [(true, "Primary Goals"), (false, "Secondary Goals")] {
        rows.push((true, false, false, vec![header.to_string()]));
        let mut found = false;
        for goal in goals.iter().filter(|x| x.primary == primary) {
            if goal.completed && !show_completed {
                continue;
            }
            // uc: tnmPersonaScreenGoals.PopulateGoalsByType
            // The Nameless Mod hides the Black ICE goal while in DXI (mission 21).
            if crate::tnmmode::active() && goal.name.eq_ignore_ascii_case("BlackICE") && crate::legendary::mission() == 21 {
                continue;
            }
            found = true;
            let text = if goal.completed {
                format!("{} [Completed]", goal.text)
            } else {
                goal.text.clone()
            };
            rows.push((false, goal.completed, true, wrap(&f.small, &text, 574 - 16)));
        }
        if !found {
            rows.push((false, true, false, vec!["None".to_string()]));
        }
    }
    rows
}

pub(super) fn notes_list() -> Vec<String> {
    crate::consys::lock()
        .as_ref()
        .map(|s| s.notes.clone())
        .unwrap_or_default()
}

pub(super) const NOTES_AREA: (i32, i32, i32, i32) = (16, 226, 574, 182);

/// The Nameless Mod's full-screen notes (the Goals screen's fullscreen button), and the light notes screen opened
/// over a terminal or keypad (F2): only the notes, from the top of the page.
pub(super) static NOTES_FULL: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub(super) static NOTES_LIGHT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn notes_full() -> bool {
    NOTES_FULL.load(std::sync::atomic::Ordering::Relaxed) || notes_light()
}

pub fn notes_light() -> bool {
    NOTES_LIGHT.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn set_notes_full(on: bool) {
    NOTES_FULL.store(on, std::sync::atomic::Ordering::Relaxed);
}

pub fn set_notes_light(on: bool) {
    let was = NOTES_LIGHT.swap(on, std::sync::atomic::Ordering::Relaxed);
    if was && !on {
        if let Ok(mut t) = LIGHT_CLOSED.lock() {
            *t = Some(std::time::Instant::now());
        }
    }
}

/// When the light notes screen last closed: the Escape that closed it isn't also the terminal's (DoPop waits 0.1 s).
pub(super) static LIGHT_CLOSED: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);

/// The light notes screen is up, or closed just now.
pub fn notes_light_recent() -> bool {
    notes_light() || LIGHT_CLOSED.lock().ok().and_then(|t| *t).is_some_and(|t| t.elapsed().as_secs_f32() < 0.2)
}

/// Where the notes are listed (CreateScrollTileWindow): under the goals, or the whole page.
pub(super) fn notes_area() -> (i32, i32, i32, i32) {
    if notes_full() {
        (16, 21, 574, 387)
    } else {
        NOTES_AREA
    }
}

/// Note boxes: (top, height, chars, line spans); 5 px text margins top and bottom, 4 px between boxes.
pub(super) fn note_boxes(f: &Fonts, search: &str) -> Vec<(i32, i32, Vec<char>, Vec<(usize, usize)>)> {
    let mut y = 0;
    let want = search.to_lowercase();
    notes_list()
        .iter()
        .map(|n| {
            let chars: Vec<char> = n.chars().collect();
            // A search shows only the notes holding its text (the rest keep their place in the list, empty).
            if !want.is_empty() && !n.to_lowercase().contains(&want) {
                return (y, 0, chars, vec![(0, 0)]);
            }
            let spans = note_spans(&f.small, &chars, NOTES_AREA.2 - 20);
            let h = spans.len() as i32 * f.small.height + 10;
            let r = (y, h, chars, spans);
            y += h + 4;
            r
        })
        .collect()
}

pub(super) fn goals_hits(
    ui: &PersonaUi,
    f: &Fonts,
    cx: i32,
    cy: i32,
    hits: &mut Vec<(PB, (i32, i32, i32, i32), bool)>,
) {
    hits.push((
        PB::ConfirmNotes,
        checkbox_rect(f, cx, 604, 13, cy + 412, CONFIRM_NOTES_LABEL),
        true,
    ));
    // The fonts aren't at hand here; the note rows are hit-tested in draw order below, so register the whole
    // notes area per note using the cached layout from the last draw.
    if !notes_full() {
        hits.push((PB::ShowCompleted, (cx + 604 - 13 - 200, cy + 180, 200, 14), true));
    }
    hits.push((PB::AddNote, (cx + 10, cy + 411, 89, 16), true));
    hits.push((
        PB::DeleteNote,
        (cx + 10 + 90, cy + 411, 89, 16),
        ui.note_sel.is_some(),
    ));
    if their!("bShowPinnedNotesOnScreen") {
        hits.push((PB::PinNote, (cx + 10 + 180, cy + 411, 89, 16), ui.note_sel.is_some()));
    }
    if crate::tnmmode::active() {
        let full = notes_full();
        let dy = if full { -205 } else { 0 };
        hits.push((PB::SearchBox, (cx + 183, cy + 209 + dy, 280, 14), true));
        hits.push((PB::Search, (cx + 464, cy + 206 + dy, 100, 16), true));
        if !notes_light() {
            hits.push((PB::Fullscreen, (cx + 576, cy + if full { 1 } else { 206 }, 16, 16), true));
        }
    }
    let boxes = NOTE_HITS.lock().map(|v| v.clone()).unwrap_or_default();
    for (i, (y, h)) in boxes.into_iter().enumerate() {
        if h == 0 {
            continue;
        }
        let top = (y - ui.scroll).max(0);
        let area = notes_area();
        let bottom = (y + h - ui.scroll).min(area.3);
        if bottom > top {
            hits.push((
                PB::Note(i),
                (
                    cx + area.0,
                    cy + area.1 + top,
                    area.2,
                    bottom - top,
                ),
                true,
            ));
        }
    }
}

pub(super) static NOTE_HITS: std::sync::Mutex<Vec<(i32, i32)>> = std::sync::Mutex::new(Vec::new());

pub(super) fn draw_goals(
    c: &mut Canvas,
    ctx: &mut Ctx,
    ui: &mut PersonaUi,
    cx: i32,
    cy: i32,
    state: &dyn Fn(PB) -> usize,
) -> i32 {
    let f = ctx.fonts;
    let notes_title = s_default(ctx, "PersonaScreenGoals", "NotesTitleText", "Notes");
    // The Nameless Mod's full-screen notes (TNMPersonaScreenNotesFullscreen / NotesLight): no goals, the notes from
    // the top of the page.
    let full = notes_full();
    let dy = if full { -205 } else { 0 };
    c.text(
        &f.headers,
        cx + 9,
        cy + 209 + dy,
        300,
        f.headers.height,
        HAlign::Left,
        VAlign::Top,
        crate::menuui::h_col(2),
        &notes_title,
    );
    // Goals.
    if !full {
    let (gx, gy, gw, gh) = (cx + 16, cy + 21, 574, 154);
    c.set_clip(Some((gx, gy, gw, gh)));
    let mut y = gy;
    for (header, completed, bullet, lines) in goal_rows(f, ui.show_completed) {
        if header {
            c.text(
                &f.headers,
                gx,
                y,
                gw,
                f.headers.height + 2,
                HAlign::Left,
                VAlign::Center,
                crate::menuui::h_col(7),
                &lines[0],
            );
            y += f.headers.height + 2;
            continue;
        }
        let col = if completed {
            crate::menuui::h_col(8).map(|v| v / 2)
        } else {
            crate::menuui::h_col(8)
        };
        if bullet {
            c.text(
                &f.small,
                gx,
                y,
                12,
                f.small.height,
                HAlign::Left,
                VAlign::Top,
                col,
                "~",
            );
        }
        for l in &lines {
            c.text(
                &f.small,
                gx + 12,
                y,
                gw - 12,
                f.small.height,
                HAlign::Left,
                VAlign::Top,
                col,
                l,
            );
            y += f.small.height;
        }
    }
    c.set_clip(None);
    let lab = s_default(
        ctx,
        "PersonaScreenGoals",
        "DisplayCompletedGoals",
        "Display C|&ompleted Goals",
    );
    let r = checkbox_rect(f, cx, 604, 13, cy + 180, &lab);
    draw_checkbox(c, ctx, r, &lab, ui.show_completed, true);
    }
    // TNMPersonaFullscreenButton (576, 206) / TNMPersonaUnFullscreenButton (576, 1).
    // uc: tnmPersonaScreenGoals.CreateNotesButtons, TNMPersonaScreenNotesFullscreen.CreateNotesButtons
    if crate::tnmmode::active() && !notes_light() {
        let cls = if full { "TNMPersonaUnFullscreenButton" } else { "TNMPersonaFullscreenButton" };
        draw_border_button(c, ctx, cls, cx + 576, cy + if full { 1 } else { 206 }, 16, state(PB::Fullscreen));
    }
    // Notes: each in its bracketed box; the selected one in the focus box.
    let boxes = note_boxes(f, &ui.search_applied);
    *NOTE_HITS.lock().unwrap_or_else(|e| e.into_inner()) = boxes.iter().map(|b| (b.0, b.1)).collect();
    let area = notes_area();
    let (nx, ny, nw, nh) = (cx + area.0, cy + area.1, area.2, area.3);
    c.set_clip(Some((nx, ny, nw, nh)));
    let normal: [Option<std::sync::Arc<crate::uicanvas::UiTex>>; 9] = [
        "TL", "TR", "BL", "BR", "Left", "Right", "Top", "Bottom", "Center",
    ]
    .map(|n| ctx.hud.ui(ctx.assets, &format!("PersonaNoteNormal_{n}")));
    let focus: [Option<std::sync::Arc<crate::uicanvas::UiTex>>; 9] = [
        "TL", "TR", "BL", "BR", "Left", "Right", "Top", "Bottom", "Center",
    ]
    .map(|n| ctx.hud.ui(ctx.assets, &format!("PersonaNoteFocus_{n}")));
    // A click on a note: put the cursor at the nearest character.
    if let Some((i, (mx, my))) = ui.note_click.take() {
        if let (Some((y, _, chars, spans)), Some(ed)) = (boxes.get(i), ui.edit.as_mut()) {
            let top = ny + y - ui.scroll + 5;
            let line = (((my - top).max(0)) / f.small.height.max(1)) as usize;
            let line = line.min(spans.len() - 1);
            ed.cursor = index_at_x(&f.small, chars, spans[line], mx - (nx + 10));
            ed.anchor = None;
            ed.goal_x = None;
            ed.blink = 0.0;
        }
    }
    let mut total = 0;
    for (i, (y, h, chars, spans)) in boxes.iter().enumerate() {
        if *h == 0 {
            continue;
        }
        let top = ny + y - ui.scroll;
        let t = if ui.note_sel == Some(i) {
            &focus
        } else {
            &normal
        };
        c.borders(nx, top, nw, *h, t, Style::Masked, crate::menuui::h_col(7));
        let ed = ui.edit.filter(|_| ui.note_sel == Some(i));
        let sel = ed
            .and_then(|e| e.anchor.filter(|a| *a != e.cursor).map(|a| (a.min(e.cursor), a.max(e.cursor))));
        for (k, &(s0, s1)) in spans.iter().enumerate() {
            let ly = top + 5 + k as i32 * f.small.height;
            let line: String = chars[s0..s1].iter().filter(|c| **c != '\n').collect();
            c.text(&f.small, nx + 10, ly, nw - 20, f.small.height, HAlign::Left, VAlign::Top, crate::menuui::h_col(9), &line);
            // Selected area: Solid in the text colour, the text over it in black.
            if let Some((a, b)) = sel {
                let (a, b) = (a.max(s0), b.min(s1));
                if a < b {
                    let x0 = nx + 10 + x_of(&f.small, chars, s0, a);
                    let part: String = chars[a..b].iter().filter(|c| **c != '\n').collect();
                    let pw = f.small.width(&part);
                    c.fill(x0, ly, pw, f.small.height, Style::Normal, crate::menuui::h_col(9));
                    c.text(&f.small, x0, ly, pw + 2, f.small.height, HAlign::Left, VAlign::Top, [0, 0, 0], &part);
                }
            }
        }
        // Insertion point: a thin bar in the cursor colour, blinking.
        if let Some(e) = ed {
            if (e.blink % 1.0) < 0.6 && !ui.asking_delete {
                let line = span_of(spans, e.cursor);
                let x = nx + 10 + x_of(&f.small, chars, spans[line].0, e.cursor);
                let ly = top + 5 + line as i32 * f.small.height;
                c.fill(x, ly, 1, f.small.height, Style::Normal, crate::menuui::h_col(13));
            }
        }
        total = y + h;
    }
    c.set_clip(None);
    if crate::tnmmode::active() {
        // tnmPersonaScreenGoals.CreateNotesButtons: "Search" label, its edit box and button (the mod's strings).
        let label = s_default(ctx, "tnmPersonaScreenGoals", "strSearch", "");
        c.text(&f.headers, cx + 133, cy + 209 + dy, 50, f.headers.height, HAlign::Left, VAlign::Top, crate::menuui::h_col(7), &label);
        c.fill(cx + 183, cy + 209 + dy, 280, 14, Style::Normal, [0, 0, 0]);
        let edges: [Option<std::sync::Arc<crate::uicanvas::UiTex>>; 9] = [
            "TL", "TR", "BL", "BR", "Left", "Right", "Top", "Bottom", "Center",
        ]
        .map(|n| ctx.hud.ui(ctx.assets, &format!("PersonaNote{}_{n}", if ui.search_focus { "Focus" } else { "Normal" })));
        c.borders(cx + 183, cy + 207 + dy, 280, 18, &edges, Style::Masked, crate::menuui::h_col(7));
        c.text(&f.small, cx + 187, cy + 210 + dy, 272, f.small.height, HAlign::Left, VAlign::Top, crate::menuui::h_col(9), &ui.search);
        if ui.search_focus {
            let x = cx + 187 + f.small.width(&ui.search);
            c.fill(x, cy + 210 + dy, 1, f.small.height, Style::Normal, crate::menuui::h_col(13));
        }
        let btn = s_default(ctx, "tnmPersonaScreenGoals", "strSearchButton", "");
        draw_button(c, ctx.hud, ctx.assets, &f.headers, cx + 464, cy + 206 + dy, 100, &btn, state(PB::Search), true);
    }
    let add = s_default(ctx, "PersonaScreenGoals", "AddButtonLabel", "Add |&Note");
    let del = s_default(
        ctx,
        "PersonaScreenGoals",
        "DeleteButtonLabel",
        "|&Delete Note",
    );
    draw_button(
        c,
        ctx.hud,
        ctx.assets,
        &f.headers,
        cx + 10,
        cy + 411,
        89,
        &add,
        state(PB::AddNote),
        true,
    );
    draw_button(
        c,
        ctx.hud,
        ctx.assets,
        &f.headers,
        cx + 100,
        cy + 411,
        89,
        &del,
        state(PB::DeleteNote),
        true,
    );
    if their!("bShowPinnedNotesOnScreen") {
        let pinned = ui.note_sel.is_some_and(|i| crate::consys::lock().as_ref().is_some_and(|s| s.notes.get(i).is_some_and(|n| s.pinned.contains(n))));
        draw_button(c, ctx.hud, ctx.assets, &f.headers, cx + 190, cy + 411, 89, if pinned { "Unpin Note" } else { "Pin Note" }, state(PB::PinNote), true);
    }
    let conf = s_default(
        ctx,
        "PersonaScreenGoals",
        "ConfirmNoteDeletionLabel",
        CONFIRM_NOTES_LABEL,
    );
    let r = checkbox_rect(f, cx, 604, 13, cy + 412, &conf);
    draw_checkbox(c, ctx, r, &conf, !ui.no_confirm_notes, true);
    want_bar(0, (nx, ny, nw, nh), (total - nh).max(0));
    (total - nh).max(0)
}

pub(super) const CONFIRM_NOTES_LABEL: &str = "Confirm Note Deletion";

pub(super) fn delete_selected_note(ui: &mut PersonaUi) {
    ui.edit = None;
    ui.note_click = None;
    if let Some(i) = ui.note_sel.take() {
        if let Some(st) = crate::consys::lock().as_mut() {
            if i < st.notes.len() {
                let n = st.notes.remove(i);
                st.pinned.retain(|p| *p != n);
            }
        }
    }
}

/// Lines of a note as char ranges [start, end): '\n' breaks a line, words wrap at spaces (a line keeps its
/// trailing space), a word longer than the line breaks where it must (EditWindow word wrap).
pub(super) fn note_spans(font: &crate::uicanvas::UiFont, chars: &[char], width: i32) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut w = 0;
    let mut last_break: Option<usize> = None;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '\n' {
            out.push((start, i));
            start = i + 1;
            w = 0;
            last_break = None;
            i += 1;
            continue;
        }
        let cw = font.width(&c.to_string());
        if w + cw > width && i > start {
            let at = match last_break {
                Some(b) if b > start => b,
                _ => i,
            };
            out.push((start, at));
            start = at;
            w = chars[start..i].iter().map(|c| font.width(&c.to_string())).sum();
            last_break = None;
            continue;
        }
        w += cw;
        if c == ' ' {
            last_break = Some(i + 1);
        }
        i += 1;
    }
    out.push((start, chars.len()));
    out
}

/// The line holding a cursor position (at a wrap point, the start of the next line).
pub(super) fn span_of(spans: &[(usize, usize)], cursor: usize) -> usize {
    let mut k = 0;
    for (i, &(s, _)) in spans.iter().enumerate() {
        if s <= cursor {
            k = i;
        }
    }
    k
}

pub(super) fn x_of(font: &crate::uicanvas::UiFont, chars: &[char], from: usize, to: usize) -> i32 {
    chars[from..to.min(chars.len())]
        .iter()
        .map(|c| font.width(&c.to_string()))
        .sum()
}

/// The char boundary on a line nearest to x.
pub(super) fn index_at_x(font: &crate::uicanvas::UiFont, chars: &[char], span: (usize, usize), x: i32) -> usize {
    let mut acc = 0;
    // A wrapped line's trailing space belongs before the next line's start.
    let end = if span.1 > span.0 && chars.get(span.1 - 1) == Some(&' ') && span.1 < chars.len() {
        span.1 - 1
    } else {
        span.1
    };
    for i in span.0..end {
        let cw = font.width(&chars[i].to_string());
        if x < acc + cw / 2 {
            return i;
        }
        acc += cw;
    }
    end
}

pub(super) fn note_text(i: usize) -> Option<String> {
    crate::consys::lock().as_ref().and_then(|s| s.notes.get(i).cloned())
}

pub(super) fn set_note_text(i: usize, t: String) {
    if let Some(st) = crate::consys::lock().as_mut() {
        if let Some(n) = st.notes.get_mut(i) {
            *n = t;
        }
    }
}

/// PersonaNotesEditWindow (EditWindow, multi-line, insert mode): typing, Backspace / Delete, arrows, Home / End,
/// Enter for a new line, Ctrl+A selects all; a selection is replaced by what's typed. Backslashes are filtered
/// (FilterChar). The text goes straight into the note (SaveNote).
pub(super) fn edit_note_keys(ui: &mut PersonaUi, inp: &Input, f: &Fonts) {
    use bevy::input::keyboard::KeyCode as K;
    // The goals screen's note (PersonaNotesEditWindow) or a note on an image (PersonaImageNoteWindow: the same
    // multi-line editor, sized to its text, at most 200 characters).
    let img = ui.edit_img.clone();
    let Some(mut ed) = ui.edit else { return };
    let i = ui.note_sel.unwrap_or(0);
    let text = match &img {
        Some((cl, k)) => image_note_text(cl, *k),
        None => ui.note_sel.and_then(note_text),
    };
    let Some(text) = text else {
        ui.edit = None;
        return;
    };
    let mut chars: Vec<char> = text.chars().collect();
    let mut changed = false;
    let width = if img.is_some() { 4000 } else { NOTES_AREA.2 - 20 };
    for (k, t) in &inp.typed {
        ed.blink = 0.0;
        let sel = ed.anchor.filter(|a| *a != ed.cursor).map(|a| (a.min(ed.cursor), a.max(ed.cursor)));
        let delete_sel = |chars: &mut Vec<char>, ed: &mut NoteEdit| -> bool {
            if let Some((a, b)) = sel {
                chars.drain(a..b);
                ed.cursor = a;
                ed.anchor = None;
                true
            } else {
                ed.anchor = None;
                false
            }
        };
        match k {
            K::Escape | K::Tab => {}
            K::Backspace => {
                if !delete_sel(&mut chars, &mut ed) && ed.cursor > 0 {
                    ed.cursor -= 1;
                    chars.remove(ed.cursor);
                }
                changed = true;
                ed.goal_x = None;
            }
            K::Delete => {
                if !delete_sel(&mut chars, &mut ed) && ed.cursor < chars.len() {
                    chars.remove(ed.cursor);
                }
                changed = true;
                ed.goal_x = None;
            }
            K::ArrowLeft | K::ArrowRight | K::Home | K::End | K::ArrowUp | K::ArrowDown => {
                let from = ed.cursor;
                let spans = note_spans(&f.small, &chars, width);
                let line = span_of(&spans, ed.cursor);
                let mut vertical = false;
                ed.cursor = match k {
                    K::ArrowLeft => match (sel, inp.shift) {
                        (Some((a, _)), false) => a,
                        _ => ed.cursor.saturating_sub(1),
                    },
                    K::ArrowRight => match (sel, inp.shift) {
                        (Some((_, b)), false) => b,
                        _ => (ed.cursor + 1).min(chars.len()),
                    },
                    K::Home if inp.ctrl => 0,
                    K::End if inp.ctrl => chars.len(),
                    K::Home => spans[line].0,
                    K::End => {
                        let (s, e) = spans[line];
                        if e > s && e < chars.len() && chars[e - 1] == ' ' && line + 1 < spans.len() && spans[line + 1].0 == e {
                            e - 1
                        } else {
                            e
                        }
                    }
                    _ => {
                        vertical = true;
                        let gx = ed.goal_x.unwrap_or_else(|| x_of(&f.small, &chars, spans[line].0, ed.cursor));
                        ed.goal_x = Some(gx);
                        let target = if *k == K::ArrowUp {
                            line.checked_sub(1)
                        } else {
                            (line + 1 < spans.len()).then_some(line + 1)
                        };
                        match target {
                            Some(l) => index_at_x(&f.small, &chars, spans[l], gx),
                            None if *k == K::ArrowUp => 0,
                            None => chars.len(),
                        }
                    }
                };
                if !vertical {
                    ed.goal_x = None;
                }
                if inp.shift {
                    ed.anchor = Some(ed.anchor.unwrap_or(from));
                } else {
                    ed.anchor = None;
                }
            }
            K::KeyA if inp.ctrl => {
                ed.anchor = Some(0);
                ed.cursor = chars.len();
            }
            K::Enter | K::NumpadEnter => {
                delete_sel(&mut chars, &mut ed);
                chars.insert(ed.cursor, '\n');
                ed.cursor += 1;
                changed = true;
                ed.goal_x = None;
            }
            _ => {
                if inp.ctrl {
                    continue;
                }
                let Some(t) = t else { continue };
                let add: Vec<char> = t.chars().filter(|c| !c.is_control() && *c != '\\').collect();
                if add.is_empty() {
                    continue;
                }
                delete_sel(&mut chars, &mut ed);
                for c in add {
                    chars.insert(ed.cursor, c);
                    ed.cursor += 1;
                }
                changed = true;
                ed.goal_x = None;
            }
        }
    }
    if changed {
        match &img {
            Some((cl, k)) => {
                chars.truncate(200);
                ed.cursor = ed.cursor.min(chars.len());
                set_image_note_text(cl, *k, chars.into_iter().collect());
            }
            None => set_note_text(i, chars.into_iter().collect()),
        }
    }
    ui.edit = Some(ed);
}
