//! Drawing the menus: frames, buttons, choices, pictures, the pointer.

use super::*;

pub(super) fn title_width(f: &Frame, fonts: &Fonts) -> i32 {
    (31 + fonts.title.width(&label(&f.title)).min(400) + 45).max(f.min_title)
}

/// MenuUIMenuButtonWindow: the big main-menu buttons with their light.
pub(super) fn menu_button(u: &mut Ui<W>, w: W, x: i32, y: i32, width: i32, s: &str, enabled: bool, font: &crate::uicanvas::UiFont) {
    let st = u.state(w, enabled);
    let set = if st == 2 { "Pressed" } else { "Normal" };
    let face = m_col(3);
    let style = if crate::settings::menu_translucent() { Style::Translucent } else { Style::Masked };
    u.draw(&format!("MenuMainButton{set}_Left"), x + 9, y, 5, 27, style, face);
    if let Some(t) = u.tex(&format!("MenuMainButton{set}_Center")) {
        u.c.texture(x + 14, y, width - 14 - 20, 27, 0, 0, &t, style, face);
    }
    u.draw(&format!("MenuMainButton{set}_Right"), x + width - 20, y, 20, 27, style, face);
    let off = if st == 2 { 1 } else { 0 };
    // bTranslucentText: the text adds onto the button.
    let col = m_btn(st);
    let lines = label(s);
    let tw = font.width(&lines);
    let tx = x - 4 + off + (width - tw) / 2;
    let ty = y + 1 + off + (27 - font.height) / 2;
    for (bi, ch) in lines.char_indices() {
        let gx = tx + font.width(&lines[..bi]);
        if let Some((page, g)) = font.font.glyph(ch) {
            if let Some(tex) = font.pages.get(page) {
                let tex = tex.clone();
                u.c.texture(gx, ty, g.w, g.h, g.u, g.v, &tex, Style::Translucent, col);
            }
        }
    }
    let light = if st == 1 || st == 2 { "MenuMainLight_Focus" } else { "MenuMainLight_Normal" };
    u.draw(light, x, y, 7, 27, Style::Translucent, face);
    u.c.note(x, y, width, 27, s);
    u.hit(w, (x, y, width, 27), enabled);
}

/// MenuUISliderButtonWindow at (x, y): bar, thumb at the tick, value box.
pub(super) fn slider(u: &mut Ui<W>, w: W, x: i32, y: i32, c: &Choice, scale_w: i32, show_text: bool) {
    let face = m_col(3);
    u.draw("MenuSliderBar", x, y, scale_w, 21, Style::Masked, face);
    if let ChoiceKind::Slider { ticks, .. } = &c.kind {
        let span = scale_w - 16;
        let tx = x + 8 + (c.slider_tick() * span) / (ticks - 1).max(1) - 4;
        u.draw("MenuSlider", tx, y + 3, 9, 15, Style::Masked, face);
    }
    u.hit(w, (x, y, scale_w, 21), true);
    if show_text {
        info_button(u, x + 184, y + 1, 60, &c.value_text(), m_btn(0));
    }
}

/// Lean Updates (perf.rs): a window layer's last drawing.
#[derive(Default)]
pub(super) struct Drawn {
    /// What its image was drawn from (`win_key` and the frame's inputs), when drawing again from the same would
    /// give the same picture and leave the window as it is; None draws it again.
    pub(super) key: Option<u64>,
    /// The hit rectangles that drawing made.
    pub(super) hits: Vec<(W, Rect, bool)>,
    /// Its canvas, kept for the next drawing.
    pub(super) canvas: Option<Canvas>,
}

/// Feeds a value's Debug text to a hasher (for key parts without Hash).
pub(super) fn hash_debug(h: &mut impl Hasher, v: &impl std::fmt::Debug) {
    struct Feed<'a, H>(&'a mut H);
    impl<H: Hasher> std::fmt::Write for Feed<'_, H> {
        fn write_str(&mut self, s: &str) -> std::fmt::Result {
            self.0.write(s.as_bytes());
            Ok(())
        }
    }
    let _ = std::fmt::Write::write_fmt(&mut Feed(h), format_args!("{v:?}"));
}

pub(super) fn edit_key(e: &Edit, h: &mut impl Hasher) {
    let Edit { text, cur, anchor, max, scroll, org } = e;
    (text, cur, anchor, max, scroll, org).hash(h);
}

pub(super) fn choice_key(c: &Choice, h: &mut impl Hasher) {
    let Choice { key, label, help, kind, value, saved, info_w, info_x, control_x, voff, dropdown } = c;
    (key, label, help, value.to_bits(), saved.to_bits(), info_w, info_x, control_x, voff, dropdown).hash(h);
    match kind {
        ChoiceKind::Enum(v) => (0u8, v).hash(h),
        ChoiceKind::Slider { ticks, start, end, labels } => (1u8, ticks, start.to_bits(), end.to_bits(), labels).hash(h),
        ChoiceKind::Action { action, invoke } => (2u8, action, invoke).hash(h),
    }
}

/// Lean Updates: the window's part of what `draw_win` reads - all of the window (destructured, so a new field
/// can't be missed) and the outside state its body's drawing asks for.
pub(super) fn win_key(win: &Win, h: &mut impl Hasher) {
    let Win { f, body, pos, focus, hides_below, drop } = win;
    let Frame {
        class, title, cw, ch, voff, textures, cols, left_edge, right_edge, bar, help, help_always, help_y, actions,
        shadow, escape_saves, min_title, cuts, dups,
    } = f;
    (class, title, cw, ch, voff, textures, cols, left_edge, right_edge, bar, help, help_always).hash(h);
    (help_y, actions, shadow, escape_saves, min_title, cuts, dups).hash(h);
    (pos, hides_below, drop).hash(h);
    hash_debug(h, focus);
    std::mem::discriminant(body).hash(h);
    match body {
        Body::Menu { buttons, x, w, notes } => {
            (x, w, buttons.len(), notes).hash(h);
            for MenuBtn { label, y, action, invoke, key, enabled } in buttons {
                (label, y, action, invoke, key, enabled).hash(h);
            }
        }
        Body::Choices { choices } => {
            choices.len().hash(h);
            for c in choices {
                choice_key(c, h);
            }
        }
        Body::NewGame(NewGame { name, portrait, retro_morpheus, male_interactions, skills, order, sel, difficulty, desc_scroll, multiplayer }) => {
            edit_key(name, h);
            (portrait, retro_morpheus, male_interactions, order, sel, difficulty.to_bits(), desc_scroll, multiplayer).hash(h);
            if crate::tnmmode::active() {
                crate::tnmlook::pending().hash(h);
            }
            hash_debug(h, skills);
            crate::travel::lddp().hash(h);
        }
        Body::Keys(Keys { sel, scroll, waiting, map, note, pad, pad_map }) => {
            (sel, scroll, waiting, map, note, pad, pad_map).hash(h);
            hash_debug(h, &crate::gamepad::glyph_kind());
        }
        Body::Msg(Msg { text, yes_no, purpose }) => {
            (text, yes_no).hash(h);
            hash_debug(h, purpose);
        }
        Body::SaveLoad(SaveLoad { saving, games, chars, open, list, sel, scroll, edit, confirm_delete, snap }) => {
            (saving, sel, scroll, confirm_delete, chars).hash(h);
            let mut opened: Vec<&String> = open.iter().collect();
            opened.sort();
            opened.hash(h);
            hash_debug(h, games);
            hash_debug(h, list);
            edit_key(edit, h);
            // The picture is loaded into `snap` only when the selected file changes: its file stands for it.
            snap.as_ref().map(|(p, t)| (p, t.is_some())).hash(h);
            // The Save button, and the dates (the time zone).
            (crate::save::can_save(false), crate::save::format_date(0)).hash(h);
        }
        Body::Welcome(scroll) => scroll.hash(h),
        Body::TnmAch(tv) => {
            (tv.cat, tv.sel, tv.scroll, tv.sort, tv.desc_scroll).hash(h);
            for (a, got) in crate::tnmach::list() {
                (a.id, got).hash(h);
            }
        }
        Body::Achieve(AchieveView { scroll, chars, global }) => {
            scroll.hash(h);
            for c in chars {
                let mut u: Vec<_> = c.unlocked.iter().collect();
                u.sort();
                (&c.name, u).hash(h);
            }
            let mut g: Vec<_> = global.iter().collect();
            g.sort();
            g.hash(h);
        }
        Body::Keypad(KeypadWin { blocker, valid, input, wait, instant, noted }) => {
            // The drawing reads whether a result shows and which, not the time left on it.
            (blocker, valid, input, wait.map(|w| w.1), instant, noted).hash(h);
            (crate::diegetic::keypad_active(), crate::gamepad::pad_in_use()).hash(h);
            hash_debug(h, &crate::gamepad::glyph_kind());
        }
        Body::Host(MpHost { choices, name, code, players, offline, open, direct, note, lobby, all_ready, copied }) => {
            choices.len().hash(h);
            for c in choices {
                choice_key(c, h);
            }
            (name, code, players, offline, open, direct, note, lobby, all_ready, copied.is_some()).hash(h);
        }
        Body::Wait(MpWait { rows, ready, connected, scroll }) => (rows, ready, connected, scroll).hash(h),
        Body::DmChar(d) => {
            edit_key(&d.name, h);
            hash_debug(h, &d.c);
            (d.sel, d.scroll, d.others.len(), &d.weapons).hash(h);
        }
        Body::Mods(m) => m.key(h),
        Body::TnmList(l) => hash_debug(h, l),
        Body::Juke(v) => {
            (v.cd, v.sel, v.scroll, v.rows.len(), &v.now).hash(h);
            // The position readout (UpdatePosition, twice a second).
            ((juke_pos(v, juke_now()) * 2.0) as i64).hash(h);
        }
        Body::Loadout(l) => {
            edit_key(&l.name, h);
            hash_debug(h, &l.c);
            hash_debug(h, &l.b);
            (l.sel, l.scroll, l.idx).hash(h);
        }
        Body::Join(MpJoin { code }) => code.hash(h),
        Body::Addr(MpAddr { edit }) => edit_key(edit, h),
        Body::Chars(MpChars { list, rows, room, sel, scroll }) => (list, rows, room, sel, scroll).hash(h),
        Body::Browse(MpBrowse { rooms, state, list_ms, filters, shown, rows, sel, scroll }) => {
            hash_debug(h, rooms);
            hash_debug(h, state);
            (list_ms, filters, shown, rows, sel, scroll).hash(h);
        }
        Body::Enhance(Enhance { items, search, sel, scroll, open, modern, master: _, mode_changed, memory }) => {
            items.len().hash(h);
            for c in items {
                choice_key(c, h);
            }
            edit_key(search, h);
            hash_debug(h, sel);
            (scroll, modern, mode_changed, open.len(), memory.len()).hash(h);
            // (The same set iterates in the same order; another order only draws again.)
            for g in open {
                g.hash(h);
            }
            for (k, v) in memory {
                (k, v.to_bits()).hash(h);
            }
        }
    }
}

/// How dark the backing under a window drawn over another one is (draw_win `over`).
pub(super) const OVER_BACKING: f32 = 1.0;

#[allow(clippy::too_many_arguments)]
/// MenuScreenAdjustColorsExample.DrawWindow (207 x 135): background and borders in the HUD theme's colours and
/// translucency, then the title / header / normal text and the two button labels.
pub(super) fn draw_colors_example(u: &mut Ui<W>, x: i32, y: i32) {
    let d = u.assets.classes.defaults("MenuScreenAdjustColorsExample");
    let bg = if crate::settings::hud_translucent() { Style::Translucent } else { Style::Masked };
    u.draw("MenuColorHUDBackground", x, y, 207, 135, bg, crate::menuui::h_col(0));
    if crate::settings::hud_borders() {
        let bs = if crate::settings::hud_border_translucent() { Style::Translucent } else { Style::Masked };
        u.draw("MenuColorHUDBorders", x, y, 207, 135, bs, crate::menuui::h_col(1));
    }
    let (headers, small) = (u.f.headers.clone(), u.f.small.clone());
    let rows = [
        (&headers, 23, 19, 90, 11, 2, "TitleBarLabel", "Title Bar"),
        (&headers, 27, 37, 90, 11, 7, "TextHeaderLabel", "Text Header"),
        (&small, 27, 56, 90, 11, 8, "TextNormalLabel", "Normal Text"),
        (&headers, 28, 110, 54, 10, 4, "ButtonPressedLabel", "Normal"),
        (&headers, 94, 110, 54, 10, 5, "ButtonNormalLabel", "Focus"),
    ];
    for (f, tx, ty, tw, th, col, key, def) in rows {
        let t = pstr(&d, key);
        let t = if t.is_empty() { def.to_string() } else { t };
        u.c.text(f, x + tx, y + ty, tw, th, HAlign::Left, VAlign::Top, crate::menuui::h_col(col), &t);
    }
}

/// `over`: the window is drawn on top of another window (message boxes); with translucent menus its client gets a
/// dark backing (ours) so the window below doesn't show through its text.
pub(super) fn draw_win(u: &mut Ui<W>, win: &mut Win, fonts: &Fonts, help_text: &str, waiting_keys: bool, over: bool) {
    let f = win.f.clone();
    let (so, _) = f.shadow.unwrap_or(((0, 0), (0, 0)));
    let (ox, oy) = (so.0, so.1);
    let (ww, wh) = win_size(&f, fonts);
    u.hit(W::Win, (0, 0, ww, wh), true);
    if let Body::Juke(v) = &mut win.body {
        draw_jukebox(u, v, juke_now());
        return;
    }
    if let Body::Keypad(k) = &win.body {
        // Diegetic keypads are used in the world: no window (diegetic.rs).
        if !crate::diegetic::keypad_active() {
            draw_keypad(u, k, fonts);
        }
        return;
    }
    // Shadow (MenuUIMessageBoxShadowWindow: two 256-wide halves, by button count).
    if f.shadow.is_some() {
        let n = match &win.body {
            Body::Msg(m) if m.yes_no => 2,
            _ => 1,
        };
        for k in 0..2 {
            if let Some(t) = u.tex(&format!("MenuMessageBoxShadow{n}_{}", k + 1)) {
                u.c.texture(k * 256, 0, t.w as i32, t.h as i32, 0, 0, &t, Style::Modulated, WHITE);
            }
        }
    }
    let translucent = crate::settings::menu_translucent();
    let tw = title_width(&f, fonts);
    // Right edge (drawn under everything else: Lower()).
    if f.right_edge {
        let (rx, ry) = (ox + tw + 1, oy + TITLE_H - 4);
        let rw = f.cw - (tw - TITLE_LEFT_BOTTOM.0) - 1 + 4;
        let rh = f.ch + 4 + 14;
        let face = m_col(3);
        u.draw("MenuRightBorder_TopLeft", rx, ry, 2, 4, Style::Masked, face);
        if let Some(t) = u.tex("MenuRightBorder_Top") {
            u.c.texture(rx + 2, ry, rw - 2 - 5, 4, 0, 0, &t, Style::Masked, face);
        }
        u.draw("MenuRightBorder_TopRight", rx + rw - 5, ry, 5, 6, Style::Masked, face);
        if let Some(t) = u.tex("MenuRightBorder_Right") {
            u.c.texture(rx + rw - 4, ry + 6, 4, rh - 6 - 13, 0, 0, &t, Style::Masked, face);
        }
        u.draw("MenuRightBorder_BottomRight", rx + rw - 4, ry + rh - 13, 4, 13, Style::Masked, face);
    }
    // Title bar.
    for (set, col) in [("Bar", m_col(3)), ("Bubble", m_col(1))] {
        u.draw(&format!("MenuTitle{set}_Left"), ox, oy, 87, TITLE_H, Style::Masked, col);
        if set == "Bar" {
            u.draw("MenuTitleBar_LeftBottom", ox, oy + TITLE_H - 1, TITLE_LEFT_BOTTOM.0, TITLE_LEFT_BOTTOM.1, Style::Masked, col);
        }
        if let Some(t) = u.tex(&format!("MenuTitle{set}_Center")) {
            u.c.texture(ox + 87, oy, tw - 187, TITLE_H, 0, 0, &t, Style::Masked, col);
        }
        u.draw(&format!("MenuTitle{set}_Right"), ox + tw - 100, oy, 100, TITLE_H, Style::Masked, col);
    }
    let ft = fonts.title.clone();
    u.text(&ft, ox + 31, oy, tw - 31, TITLE_H, HAlign::Left, VAlign::Center, m_col(2), &f.title);
    u.icon("MenuIcon_DeusEx", ox + 12, oy + 3, Style::Masked, WHITE);
    u.hit(W::Title, (ox, oy, tw, TITLE_H), true);
    // Client.
    let (cx, cy) = (ox + TITLE_LEFT_BOTTOM.0, oy + TITLE_H);
    u.c.set_clip(Some((cx, cy, f.cw, f.ch)));
    let style = if translucent { Style::Translucent } else { Style::Masked };
    if over && translucent {
        let bar = if f.bar { BAR_H } else { 0 };
        u.c.shade(cx, cy, f.cw, f.ch + bar, OVER_BACKING);
    }
    for (by, bh, shift) in art_bands(&f) {
        u.c.set_clip(Some((cx, cy + by, f.cw, bh)));
        for (i, t) in f.textures.iter().enumerate() {
            let (col, row) = (i as i32 % f.cols, i as i32 / f.cols);
            u.icon(t, cx + col * 256, cy + row * 256 - shift, style, m_col(0));
        }
    }
    u.c.set_clip(None);
    patch_art(u, &f, &win.body, cx, cy);
    draw_body(u, win, fonts, cx, cy, waiting_keys);
    // Action buttons.
    if f.bar {
        let gap = if f.left_edge { 1 } else { 0 };
        let rgap = if f.right_edge { 2 } else { 0 };
        let (bx, by, bw) = (cx + gap, cy + f.ch, f.cw - 1 - rgap);
        let (mut left, mut right) = (0, bw);
        // More buttons than the bar has room for (Restore Defaults, one of ours, OK, Cancel): the short ones on the
        // right give up their extra width.
        let total: i32 = f.actions.iter().map(|a| action_width(fonts, &a.2) + 2).sum();
        let tight = total > bw;
        for (i, (align, action, lbl, key)) in f.actions.iter().enumerate() {
            let mut w = action_width(fonts, lbl);
            if tight && *align == 2 {
                w = w.min(8 + fonts.title.width(lbl) + 14);
            }
            let x = if *align == 2 {
                right -= w;
                let x = right;
                right -= 2;
                x
            } else {
                let x = left;
                left += w + 2;
                x
            };
            let enabled = action_enabled(win, *action, key);
            action_button(u, W::Act(i as u8), bx + x, by + 1, w, lbl, enabled);
        }
    }
    if f.left_edge {
        let face = m_col(3);
        let (ex, ey, eh) = (cx - 4, oy + TITLE_H + TITLE_LEFT_BOTTOM.1, f.ch + BAR_H - TITLE_LEFT_BOTTOM.1 - 1);
        u.draw("MenuLeftBorder_Top", ex, ey, 4, 2, Style::Masked, face);
        if let Some(t) = u.tex("MenuLeftBorder_Center") {
            u.c.texture(ex, ey + 2, 4, eh - 2 - 16, 0, 0, &t, Style::Masked, face);
        }
        u.draw("MenuLeftBorder_Bottom", ex, ey + eh - 16, 4, 16, Style::Masked, face);
    }
    // Help line (MenuUIHelpWindow: margins 10, FontMenuSmall).
    if f.help && (!help_text.is_empty() || f.help_always) {
        let fs = fonts.small.clone();
        let (hx, hy, hw, hh) = (cx + 7, cy + f.help_y, f.cw - 21, 27);
        u.c.set_clip(Some((hx, hy, hw, hh)));
        u.wrapped_scroll(&fs, hx + 10, hy, hw - 20, hh, m_col(7), help_text);
        u.c.set_clip(None);
    }
}

/// The client art's pieces as (y in the client, height, shift = art y - client y). With a cut, the art above it is
/// drawn in place and the art below it moved up by its height; a dup band is drawn again right under itself and
/// the art below it moves down. Cut and dup bands are in the art's own coordinates.
pub(super) fn art_bands(f: &Frame) -> Vec<(i32, i32, i32)> {
    // (art y where it takes effect, height, dup?) in art order: a cut skips [y, y + h), a dup repeats [y - h, y).
    let mut ev: Vec<(i32, i32, bool)> = f.cuts.iter().map(|&(y, h)| (y, h, false)).collect();
    ev.extend(f.dups.iter().map(|&(y, h)| (y + h, h, true)));
    ev.sort_unstable();
    let cut: i32 = f.cuts.iter().map(|c| c.1).sum();
    let dup: i32 = f.dups.iter().map(|d| d.1).sum();
    let end = f.ch + cut - dup;
    let mut spans: Vec<(i32, i32)> = Vec::new();
    let mut src = 0;
    for (p, h, is_dup) in ev {
        if is_dup {
            spans.push((src, p));
            spans.push((p - h, p));
            src = p;
        } else {
            spans.push((src, p));
            src = p + h;
        }
    }
    spans.push((src, end));
    let mut bands = Vec::new();
    let mut dst = 0;
    for (a, b) in spans {
        if b > a {
            bands.push((dst, b - a, a - dst));
            dst += b - a;
        }
    }
    bands
}

pub(super) fn action_enabled(win: &Win, action: u8, key: &str) -> bool {
    match &win.body {
        Body::NewGame(ng) if action == 5 && key == "START" => !ng.name.text.is_empty(),
        // (Those of an overhaul's own screens that DX RUST can draw.)
        Body::NewGame(_) if action == 5 && crate::overhaul::active() => key == "HELP" || (key == "MODIFIERS" && crate::scripts::options::is_list("MenuScreenPlaythroughModifiers")),
        Body::SaveLoad(sl) if action == 5 && (key == "LOAD" || key == "DELETE") => sl.sel.and_then(|r| sl.game(r)).is_some(),
        Body::SaveLoad(sl) if action == 5 && key == "SAVE" => sl.sel.is_some() && !sl.edit.get().trim().is_empty() && crate::save::can_save(false),
        Body::Host(h) if action == ACT_START => h.open && h.all_ready,
        Body::Chars(c) if action == ACT_CHAR_GO => c.sel.is_some(),
        Body::Join(j) if action == ACT_JOIN_CODE => mp_join_act(&j.code).is_some(),
        Body::Browse(b) if action == ACT_JOIN_ROW => b.sel.is_some(),
        _ => true,
    }
}

/// The window's client area by body: menu buttons, choices, the new-game screen, the lists, message text.
pub(super) fn draw_body(u: &mut Ui<W>, win: &mut Win, fonts: &Fonts, cx: i32, cy: i32, waiting_keys: bool) {
    let focus = win.focus;
    match &mut win.body {
        Body::Menu { buttons, x, w, notes } => {
            draw_menu_buttons(u, buttons, *x, *w, fonts, cx, cy);
            for (y, text) in notes.iter() {
                draw_menu_note(u, *x, *w, *y, text, cx, cy);
            }
            if win.f.class == "MenuMain" && crate::tnmmode::active() {
                // uc: tnmMenuMain.ShowVersionInfo
                let line = TNM_VERSION_LINE.lock().map(|v| v.clone()).unwrap_or_default();
                let fh = fonts.small.height;
                let ft = fonts.small.clone();
                let left = cx - crate::menuui::TITLE_LEFT_BOTTOM.0;
                u.text(&ft, left + 57, cy + win.f.ch - fh, 400, fh, HAlign::Left, VAlign::Bottom, WHITE, &line);
            }
        }
        Body::Host(h) => draw_mp_host(u, h, &win.f, &mut win.drop, cx, cy),
        Body::Join(j) => draw_mp_join(u, j, cx, cy),
        Body::Browse(b) => draw_mp_browse(u, b, cx, cy),
        Body::Chars(c) => draw_mp_chars(u, c, cx, cy),
        Body::Addr(a) => draw_mp_addr(u, a, cx, cy),
        Body::Wait(w) => draw_mp_wait(u, w, cx, cy),
        Body::DmChar(d) => draw_dm_char(u, d, cx, cy),
        Body::Loadout(l) => draw_loadout(u, l, cx, cy),
        Body::Mods(m) => draw_mods(u, m, cx, cy),
        Body::Choices { choices } => draw_choices(u, choices, &win.f, &mut win.drop, cx, cy),
        Body::NewGame(ng) => draw_new_game(u, ng, focus, fonts, cx, cy),
        Body::Keys(k) if k.pad => draw_pad_keys(u, k, cx, cy, waiting_keys),
        Body::Enhance(en) => draw_enhance(u, en, cx, cy),
        Body::Welcome(scroll) => {
            header_button(u, W::Header(0), cx + 10, cy + 3, 322, "What's new for Deus Ex players");
            text_area(u, 0, (cx + 11, cy + 23, 369, 268), crate::welcome::TEXT, false, scroll);
        }
        Body::Achieve(av) => draw_achieve(u, av, fonts, cx, cy),
        Body::TnmAch(tv) => draw_tnm_ach(u, tv, fonts, cx, cy),
        Body::TnmList(l) => {
            let class = win.f.class.clone();
            draw_tnm_list(u, l, &class, fonts, cx, cy)
        }
        Body::Juke(_) => {}
        Body::Keys(k) => draw_keys(u, k, cx, cy, waiting_keys),
        Body::SaveLoad(sl) => draw_save_load(u, sl, fonts, cx, cy),
        Body::Keypad(_) => {}
        Body::Msg(m) if m.purpose == MsgPurpose::PadMap => {
            crate::paddiagram::draw(u, cx, cy);
        }
        Body::Msg(m) => {
            let fds = u.hud.font(u.assets, "FontMenuHeaders_DS").unwrap_or(fonts.headers.clone());
            let (tx, ty, tw, th) = (cx + 20, cy + 14, win.f.cw - 40, win.f.ch - 28);
            u.wrapped(&fds, tx, ty, tw, th, HAlign::Center, VAlign::Center, m_col(8), &m.text);
        }
    }
}

/// MenuUIMenuWindow: the big buttons in their column.
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_menu_buttons(u: &mut Ui<W>, buttons: &[MenuBtn], x: i32, w: i32, fonts: &Fonts, cx: i32, cy: i32) {
    let font = u.hud.font(u.assets, "DXFonts.MainMenuTrueType").unwrap_or_else(|| fonts.title.clone());
    for (i, b) in buttons.iter().enumerate() {
        menu_button(u, W::MenuBtn(i as u8), cx + x, cy + b.y, w, &b.label, b.enabled, &font);
    }
}

/// MenuUIScreenWindow: choice rows (enum value boxes, sliders), the colours example, an open drop-down, the
/// brightness bars.
pub(super) fn draw_choices(u: &mut Ui<W>, choices: &[Choice], f: &Frame, open_drop: &mut Option<(u8, i32)>, cx: i32, cy: i32) {
    // (x, width) of a row's value box: the art's well on the Display art, and never past the window's edge.
    let display = display_art(f);
    let boxed = |c: &Choice| if display { (270, DISPLAY_INFO_W) } else { (c.info_x, c.info_w.min(f.cw - 7 - c.info_x - 8)) };
    for (i, c) in choices.iter().enumerate() {
        let y = cy + 27 + i as i32 * 36 - c.voff;
        let (info_x, info_w) = boxed(c);
        action_button(u, W::ChoiceBtn(i as u8), cx + 7, y + c.voff, 243, &c.label, true);
        match &c.kind {
            ChoiceKind::Enum(_) => {
                crate::menuui::info_button_room(u, cx + 7 + info_x, y, info_w, if c.dropdown { 17 } else { 0 }, &c.value_text(), m_btn(0));
                if c.dropdown {
                    let st = if open_drop.map(|d| d.0) == Some(i as u8) { "Pressed" } else { "Normal" };
                    u.draw(&format!("MenuVScrollDownButton_{st}"), cx + 7 + info_x + info_w - 17, y + 2, 15, 15, Style::Masked, m_col(3));
                }
                u.hit(W::ChoiceVal(i as u8), (cx + 7 + info_x, y, info_w, 19), true);
            }
            // Ours: a slider with no room for its bar on this frame (Field of View on the Display screen) is a
            // value box that steps through its ticks on click, like an enum.
            ChoiceKind::Slider { .. } if 7 + c.control_x + 177 > f.cw => {
                info_button(u, cx + 7 + info_x, y, info_w, &c.value_text(), m_btn(0));
                u.hit(W::ChoiceVal(i as u8), (cx + 7 + info_x, y, info_w, 19), true);
            }
            ChoiceKind::Slider { .. } => {
                let wide = c.key != "AdjustBrightness";
                slider(u, W::Slider(i as u8), cx + 7 + c.control_x, y, c, 177, wide);
            }
            ChoiceKind::Action { .. } => {}
        }
    }
    // MenuScreenAdjustColors: the MenuScreenAdjustColorsExample window at (395, 25) in the client, a
    // sample HUD window in the current HUD theme.
    if f.class == "MenuScreenAdjustColors" {
        draw_colors_example(u, cx + 395, cy + 25);
    }
    // An open drop-down: the list under (or, near the bottom, over) its value box.
    if let Some((di, mut scroll)) = *open_drop {
        if let Some(c) = choices.get(di as usize) {
            let (info_x, info_w) = boxed(c);
            if let ChoiceKind::Enum(items) = &c.kind {
                let (bx, by) = (cx + 7 + info_x, cy + 27 + di as i32 * 36 - c.voff);
                let rows: Vec<Vec<String>> = items.iter().map(|t| vec![t.clone()]).collect();
                let h = (rows.len() as i32 * ROW_H).min(10 * ROW_H) + 2;
                let bottom = cy + f.ch;
                let ly = if by + 19 + h <= bottom { by + 19 } else { (by - h).max(cy) };
                u.c.fill(bx, ly, info_w, h, Style::Normal, BLACK);
                u.c.fill(bx, ly, info_w, 1, Style::Normal, m_col(3));
                u.c.fill(bx, ly + h - 1, info_w, 1, Style::Normal, m_col(3));
                u.c.fill(bx, ly, 1, h, Style::Normal, m_col(3));
                u.c.fill(bx + info_w - 1, ly, 1, h, Style::Normal, m_col(3));
                let sel = Some(c.value.max(0.0) as usize);
                u.hit(W::Header(50), (bx, ly, info_w, h), true);
                list(u, 50, (bx + 1, ly + 1, info_w - 2, h - 2), &[info_w - 2], &rows, sel, &mut scroll, false);
            }
        }
        *open_drop = Some((di, scroll));
    }
    if f.class == "MenuScreenBrightness" {
        // Colour bars that should fade smoothly to black at the bottom.
        for (k, col) in [[255u8, 255, 255], [255, 0, 0], [0, 255, 0], [0, 0, 255]].iter().enumerate() {
            u.draw("MenuBrightnessGradient", cx + 14 + k as i32 * 136, cy + 67, 130, 137, Style::Normal, *col);
        }
        u.c.fill(cx + 14, cy + 178, 520, 1, Style::Normal, m_col(3));
    }
}

/// MenuScreenNewGame: names, portrait (LDDP portraits and checkboxes), skills list and info, upgrade buttons.
pub(super) fn draw_new_game(u: &mut Ui<W>, ng: &mut NewGame, focus: Option<W>, fonts: &Fonts, cx: i32, cy: i32) {
    let ft = fonts.title.clone();
    let fs = fonts.small.clone();
    let fh = fonts.headers.clone();
    let tnm = crate::tnmmode::active();
    let d = u.assets.classes.defaults(if tnm { "tnmMenuScreenNewGame" } else { "MenuScreenNewGame" });
    let l = |k: &str| pstr(&d, k);
    u.text(&ft, cx + 21, cy + 17, 120, ft.height, HAlign::Left, VAlign::Top, m_col(8), &l("HeaderCodeNameLabel"));
    u.text(&ft, cx + 21, cy + 73, 120, ft.height, HAlign::Left, VAlign::Top, m_col(8), &l("HeaderNameLabel"));
    u.text(&ft, cx + 21, cy + 133, 120, ft.height, HAlign::Left, VAlign::Top, m_col(8), &l("HeaderAppearanceLabel"));
    u.text(&ft, cx + 172, cy + 17, 120, ft.height, HAlign::Left, VAlign::Top, m_col(8), &l("HeaderSkillsLabel"));
    u.text(&fs, cx + 430, cy + 18, 80, fs.height, HAlign::Left, VAlign::Top, m_col(8), &l("HeaderSkillLevelLabel"));
    u.text(&fs, cx + 505, cy + 18, 80, fs.height, HAlign::Left, VAlign::Top, m_col(8), &l("HeaderPointsNeededLabel"));
    u.text(&ft, cx + 409, cy + 344, 80, ft.height, HAlign::Left, VAlign::Top, m_col(8), &l("HeaderSkillPointsLabel"));
    // Code name (fixed) and real name.
    let mut code = Edit::new(32);
    code.text = if tnm { crate::tnmmode::default_name() } else { "JC Denton" }.chars().collect();
    menu_edit(u, W::Edit(9), cx + 18, cy + 36, 113, &mut code, false, false);
    menu_edit(u, W::Edit(0), cx + 18, cy + 92, 113, &mut ng.name, focus == Some(W::Edit(0)), true);
    // Portrait and arrows.
    if tnm {
        // The Nameless Mod: texPortraits[face + eyewear + coat], and the look's buttons under it.
        let look = crate::tnmlook::pending();
        let path = d.iter().find(|p| p.name.eq_ignore_ascii_case("texPortraits") && p.index == look.portrait() as u32).and_then(|p| match &p.value {
            Value::Path(t) => Some(t.clone()),
            _ => None,
        });
        if let Some(t) = path.and_then(|p| u.hud.tex(u.assets, &p)) {
            u.c.texture(cx + 18, cy + 152, 114, 161, 0, 0, &t, Style::Masked, WHITE);
        }
        // The look in 3D over it (newgame_view.rs; the portrait stays under it until the model is up).
        crate::newgame_view::set_box(Some((cx + 18, cy + 152, 114, 161)));
        action_button(u, W::Header(30), cx + 15, cy + 333, 70, &label(&l("strCoat")), true);
        action_button(u, W::Header(31), cx + 15, cy + 350, 70, &label(&l("strEyewear")), true);
        action_button(u, W::Header(33), cx + 85, cy + 333, 70, &label(&l("strBoots")), true);
        if crate::tnmlook::vest_offered() {
            action_button(u, W::Header(32), cx + 85, cy + 350, 70, &label(&l("strVest")), true);
        }
    } else if crate::travel::lddp() {
        let sex = if ng.portrait % 2 == 1 { "Female" } else { "Male" };
        if let Some(t) = u.hud.tex(u.assets, &format!("FemJC.MenuPlayerSetupJCDenton{sex}_{}", ng.portrait / 2 + 1)) {
            u.c.texture(cx + 18, cy + 152, 114, 161, 0, 0, &t, Style::Masked, WHITE);
        }
        // MenuScreenNewGame.CreateLDDPCheckboxes (NewGameCheckBoxWindow at 3,342 and 3,362).
        let boxes = [
            (20u8, 342, "Original Morpheus?", ng.retro_morpheus, true),
            (21, 362, "Original Interactions?", ng.male_interactions, ng.portrait % 2 == 1),
        ];
        for (id, y, label, on, shown) in boxes {
            if !shown {
                continue;
            }
            let tex = if on { "MenuCheckBox_On" } else { "MenuCheckBox_Off" };
            u.draw(tex, cx + 3, cy + y, 13, 13, Style::Masked, m_col(3));
            u.text(&fs, cx + 20, cy + y, 135, 13, HAlign::Left, VAlign::Center, m_col(8), label);
            u.hit(W::Header(id), (cx + 3, cy + y - 1, 150, 15), true);
        }
    } else {
        u.draw(&format!("MenuNewGameJCDenton_{}", ng.portrait + 1), cx + 18, cy + 152, 114, 161, Style::Masked, WHITE);
    }
    u.hit(W::Portrait, (cx + 18, cy + 152, 114, 161), true);
    let lp = if u.pressed == Some(W::PortraitPrev) { "Pressed" } else { "Normal" };
    let rp = if u.pressed == Some(W::PortraitNext) { "Pressed" } else { "Normal" };
    u.draw(&format!("MenuLeftArrow_{lp}"), cx + 102, cy + 316, 14, 15, Style::Masked, m_col(3));
    u.draw(&format!("MenuRightArrow_{rp}"), cx + 117, cy + 316, 14, 15, Style::Masked, m_col(3));
    u.hit(W::PortraitPrev, (cx + 102, cy + 316, 14, 15), true);
    u.hit(W::PortraitNext, (cx + 117, cy + 316, 14, 15), true);
    // Skills list (3 columns, name in FontMenuHeaders, cost right-aligned).
    let rh = fh.height.max(fs.height) + 1;
    for (row, &i) in ng.order.iter().enumerate() {
        let s = &ng.skills.list[i];
        let y = cy + 41 + row as i32 * rh;
        if y + rh > cy + 41 + 150 {
            break;
        }
        let sel = ng.sel == Some(row);
        if sel {
            u.c.fill(cx + 172, y, 397, rh, Style::Normal, m_col(10));
        }
        let col = if sel { m_col(9) } else { m_col(8) };
        u.c.text(&fh, cx + 174, y, 262, rh, HAlign::Left, VAlign::Center, col, &s.def.name);
        u.c.text(&fs, cx + 172 + 262, y, 66, rh, HAlign::Left, VAlign::Center, col, imsim_core::skills::LEVEL_NAMES[s.level.min(3)]);
        let cost = if s.level >= 3 { "--".to_string() } else { s.def.cost[s.level].to_string() };
        u.c.text(&fs, cx + 172 + 328, y, 58, rh, HAlign::Right, VAlign::Center, col, &cost);
        u.hit(W::Row(0, row), (cx + 172, y, 397, rh), true);
    }
    // Skill info.
    if let Some(&i) = ng.sel.and_then(|r| ng.order.get(r)) {
        let s = ng.skills.list[i].def.clone();
        if !s.icon.is_empty() {
            if let Some(t) = u.hud.tex(u.assets, &s.icon) {
                u.c.texture(cx + 165 + 3, cy + 208 + 20, 24, 24, 0, 0, &t, Style::Masked, WHITE);
            }
        }
        u.c.text(&fh, cx + 165 + 39, cy + 208 + 2, 300, 12, HAlign::Left, VAlign::Top, m_col(3), &s.name);
        let (dx, dy, dw, dh) = (cx + 165 + 39, cy + 208 + 20, 362, 104);
        let lines = wrap(&fs, &label(&s.description), dw - 15);
        let content = lines.len() as i32 * fs.height;
        let inner = scrollbar(u, 1, dx, dy, dw, dh, content, &mut ng.desc_scroll);
        let lines = if inner == dw { wrap(&fs, &label(&s.description), dw) } else { lines };
        u.c.set_clip(Some((dx, dy, inner, dh)));
        for (k, l) in lines.iter().enumerate() {
            u.c.text(&fs, dx, dy + k as i32 * fs.height - ng.desc_scroll, inner, fs.height, HAlign::Left, VAlign::Top, m_col(3), l);
        }
        u.c.set_clip(None);
        u.hit(W::ScrollTrack(101), (dx, dy, inner, dh), true);
    }
    let cls = ng.sel.and_then(|r| ng.order.get(r)).map(|&i| ng.skills.list[i].def.class.clone());
    let can_up = cls.as_ref().is_some_and(|c| ng.skills.can_upgrade(c));
    let can_down = cls.as_ref().is_some_and(|c| ng.skills.level(c) > 0);
    action_button(u, W::Upgrade, cx + 164, cy + 341, 74, &l("ButtonUpgradeLabel"), can_up);
    action_button(u, W::Downgrade, cx + 241, cy + 341, 90, &l("ButtonDowngradeLabel"), can_down);
    info_button(u, cx + 487, cy + 341, 83, &ng.skills.points_avail.to_string(), m_btn(0));
}

/// Controller Bindings: actions and their pad buttons, with the button glyphs.
pub(super) fn draw_pad_keys(u: &mut Ui<W>, k: &mut Keys, cx: i32, cy: i32, waiting_keys: bool) {
    let d = u.assets.classes.defaults("MenuScreenCustomizeKeys");
    header_button(u, W::Header(0), cx + 10, cy + 3, 162, &pstr(&d, "strHeaderActionLabel"));
    header_button(u, W::Header(1), cx + 175, cy + 3, 157, &pstr(&d, "strHeaderAssignedLabel"));
    let none = pstr(&d, "NoneText");
    let kind = crate::gamepad::glyph_kind();
    let rows: Vec<Vec<String>> = crate::gamepad::PAD_ACTIONS
        .iter()
        .enumerate()
        .map(|(i, (n, _, _))| {
            let b = k.pad_map.get(i).copied().flatten().map(|b| crate::gamepad::pad_name(kind, b)).unwrap_or_else(|| none.clone());
            let b = if waiting_keys && k.sel == Some(i) { "???".into() } else { b };
            vec![n.to_string(), b]
        })
        .collect();
    list(u, 0, (cx + 11, cy + 23, 369, 268), &[164, 205], &rows, k.sel, &mut k.scroll, false);
    // The button's glyph after its name (compact plates to fit the 12-unit rows).
    let f = u.f.small.clone();
    u.c.set_clip(Some((cx + 11, cy + 23, 369 - 16, 268)));
    for (i, row) in rows.iter().enumerate() {
        let Some(b) = k.pad_map.get(i).copied().flatten() else { continue };
        if waiting_keys && k.sel == Some(i) {
            continue;
        }
        let ry = cy + 23 + i as i32 * crate::menuui::ROW_H - k.scroll;
        if ry + crate::menuui::ROW_H <= cy + 23 || ry >= cy + 23 + 268 {
            continue;
        }
        let gx = cx + 11 + 164 + 2 + f.width(&row[1]) + 5;
        crate::glyphs::draw_small(&mut u.c, kind, b, gx, ry);
    }
    u.c.set_clip(None);
}

pub(super) fn draw_achieve(u: &mut Ui<W>, av: &mut AchieveView, fonts: &Fonts, cx: i32, cy: i32) {
    let fh = fonts.headers.clone();
    let total = crate::achievements::LIST.len();
    let any = crate::achievements::LIST.iter().filter(|a| av.chars.iter().any(|c| c.unlocked.contains_key(a.0)) || av.global.contains_key(a.0)).count();
    header_button(u, W::Header(0), cx + 10, cy + 3, 222, "Achievement");
    header_button(u, W::Header(1), cx + 235, cy + 3, 97, &format!("{any} / {total}"));
    let (lx, ly, lw, lh) = (cx + 11, cy + 23, 369, 268);
    let content = total as i32 * crate::achievements::ROW;
    let inner = scrollbar(u, 0, lx, ly, lw, lh, content, &mut av.scroll);
    let head = fh.clone();
    let small = u.f.small.clone();
    crate::achievements::draw_all(&mut u.c, &head, &small, (lx, ly, inner, lh), av.scroll, &av.chars, &av.global);
    if av.chars.is_empty() {
        u.c.text(&small, lx + 4, ly + lh - 14, inner - 8, 12, HAlign::Center, VAlign::Center, m_col(8), "No character has unlocked any yet.");
    }
    // Rows for the mouse wheel and the pad's snap.
    for i in 0..total {
        let ry = ly + i as i32 * crate::achievements::ROW - av.scroll;
        let (top, bot) = (ry.max(ly), (ry + crate::achievements::ROW).min(ly + lh));
        if bot - top > 0 {
            u.hit(W::Row(0, i), (lx, top, inner, bot - top), true);
        }
    }
}

/// MenuScreenCustomizeKeys: actions and their keys.
pub(super) fn draw_keys(u: &mut Ui<W>, k: &mut Keys, cx: i32, cy: i32, waiting_keys: bool) {
    let d = u.assets.classes.defaults("MenuScreenCustomizeKeys");
    header_button(u, W::Header(0), cx + 10, cy + 3, 162, &pstr(&d, "strHeaderActionLabel"));
    header_button(u, W::Header(1), cx + 175, cy + 3, 157, &pstr(&d, "strHeaderAssignedLabel"));
    let none = pstr(&d, "NoneText");
    let rows: Vec<Vec<String>> = crate::keybinds::ACTIONS
        .iter()
        .enumerate()
        .map(|(i, (n, _))| {
            let key = k.map.get(i).map(|x| crate::keybinds::input_name(*x)).unwrap_or_else(|| none.clone());
            let key = if waiting_keys && k.sel == Some(i) { "???".into() } else { key };
            vec![n.to_string(), key]
        })
        .collect();
    list(u, 0, (cx + 11, cy + 23, 369, 268), &[164, 205], &rows, k.sel, &mut k.scroll, false);
}

/// MenuUIWindow.CreateMenuEditWindow (the clip sits 5 down, not 4 as on computers).
#[allow(clippy::too_many_arguments)]
pub(super) fn menu_edit(u: &mut Ui<W>, w: W, x: i32, y: i32, width: i32, e: &mut Edit, focused: bool, enabled: bool) {
    edit_field(u, w, x, y + 1, width, e, focused, enabled);
}

/// The help line of the top window: the focused choice's help, the keys screen's state, the Enhancements row.
pub(super) fn help_text(top_w: &Win, assets: &mut RuntimeAssets) -> String {
    match (&top_w.body, top_w.focus) {
        (Body::Choices { choices }, Some(W::ChoiceBtn(i))) => choices.get(i as usize).map(|c| c.help.clone()).unwrap_or_default(),
        (Body::Keys(k), _) => {
            let d = assets.classes.defaults("MenuScreenCustomizeKeys");
            if k.pad && k.waiting {
                "Press the controller button to assign. [Escape] cancels.".to_string()
            } else if k.pad && k.note.is_empty() {
                "Select an action and press [Enter], Double-Click or the A / Cross button, then press a controller \
                 button. [Delete] restores the default."
                    .to_string()
            } else if k.waiting {
                pstr(&d, "InputHelpText")
            } else if !k.note.is_empty() {
                k.note.clone()
            } else if !k.pad && k.sel.and_then(|i| crate::keybinds::ACTIONS.get(i)).is_some_and(|a| a.0 == crate::keybinds::LOOK_SWITCH) {
                format!("{} In multiplayer, holding this key shows the scores.", pstr(&d, "WaitingHelpText"))
            } else {
                pstr(&d, "WaitingHelpText")
            }
        }
        (Body::Enhance(en), _) => match en.sel {
            // (Each layout's keys, as it's gone through.)
            Some(Row::Item(i)) if en.items[i].key == "OneHanded" => crate::onehand::help(en.items[i].value as usize).to_string(),
            Some(Row::Item(i)) => en.items[i].help.clone(),
            Some(Row::Master) => format!("Every enhancement at once: Classic is the original game, Modern your own mix (all of them the first time). In play, {} switches with a wipe.", crate::keybinds::key_of(crate::keybinds::LOOK_SWITCH)),
            Some(Row::Group(g)) => format!("Show or hide the {} settings (Enter / click; Left closes). Type to search every setting.", en.groups().get(g).cloned().unwrap_or_default()),
            None => "Type to search the options.".into(),
        },
        (Body::Host(h), focus) => mp_host_help(h, focus, &top_w.f),
        (Body::DmChar(d), _) => d.help(),
        (Body::Loadout(l), _) => l.help(),
        (Body::Mods(m), _) => m.help(),
        (Body::Addr(_), _) => "The online services' host name or IP address, with :port when it isn't 27962 (ask whoever runs \
             the server). Empty: this PC. Save & Connect or [Enter].".into(),
        (Body::Join(_), _) => "Type the host's room code: four characters from online services, or the long direct code (Ctrl+V pastes it). Then Join Room or [Enter].".into(),
        (Body::Wait(w), _) if !w.connected => "Connecting to the host...".into(),
        (Body::Wait(w), _) if w.ready => "Ready. The game starts when the host starts it.".into(),
        (Body::Wait(_), _) => "Press Ready when you are; the host starts the game once everyone is.".into(),
        (Body::Choices { .. }, _) if top_w.f.class == "MenuScreenBrightness" => {
            pstr(&assets.classes.defaults("MenuScreenBrightness"), "HelpMessage")
        }
        _ => String::new(),
    }
}

/// Draw the top window and the ones it doesn't hide into the window layers (Lean Updates keeps unchanged ones),
/// keep the top window's hit rectangles, and offer them to the pad's snap-to.
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_windows(
    st: &mut Menus,
    hud: &mut ClassicHud,
    assets: &mut RuntimeAssets,
    images: &mut Assets<Image>,
    layers: &mut Assets<HudLayer>,
    nodes: &mut Query<(&mut bevy::ui::Node, &mut Visibility, &MaterialNode<HudLayer>), Without<MenuBackdrop>>,
    fonts: &Fonts,
    view: View,
    hover_w: Option<W>,
    waiting: bool,
    lean: bool,
) {
    let View { s, d, sf, sw, sh, .. } = view;
    let mut first = st.stack.len() - 1;
    while first > 0 && !st.stack[first].hides_below {
        first -= 1;
    }
    let help = help_text(&st.stack[st.stack.len() - 1], assets);
    let mut hits: Vec<(W, Rect, bool)> = Vec::new();
    // Read Aloud: the top window's text (kept with its canvas when it isn't drawn again).
    let mut said: Vec<crate::narrate::Said> = Vec::new();
    let n_layers = st.win_layers.len();
    let top_i = st.stack.len() - 1;
    let pressed = st.pressed;
    // Lean Updates (perf.rs): a window is drawn and uploaded again only when something its drawing reads has
    // changed - the window (win_key) or these.
    let frame_key = lean.then(|| {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (s, crate::settings::generation(), crate::uicanvas::hd_epoch(), palette(), waiting, crate::narrate::on()).hash(&mut h);
        (std::sync::Arc::as_ptr(&fonts.title), std::sync::Arc::as_ptr(&fonts.small), std::sync::Arc::as_ptr(&fonts.headers)).hash(&mut h);
        h
    });
    if lean {
        st.drawn.resize_with(n_layers.max(st.drawn.len()), Drawn::default);
    } else {
        st.drawn.clear();
        st.cursor_drawn = None;
    }
    for (li, wi) in (first..st.stack.len()).enumerate() {
        if li >= n_layers {
            break;
        }
        let pos = win_pos(&st.stack[wi], fonts, sw, sh);
        let (ww, wh) = win_size(&st.stack[wi].f, fonts);
        let is_top = wi == top_i;
        // The Nameless Mod's new-game screen on top: its 3D look over the portrait.
        if is_top && crate::tnmmode::active() && matches!(st.stack[wi].body, Body::NewGame(_)) {
            if let Some((bx, by, bw, bh)) = crate::newgame_view::box_rect() {
                let k = d / sf;
                crate::newgame_view::request(Some(((pos.0 + bx) as f32 * k, (pos.1 + by) as f32 * k, bw as f32 * k, bh as f32 * k)));
            }
        }
        let (w_pressed, w_hover) = if is_top { (pressed, hover_w) } else { (None, None) };
        let w_help = if is_top { help.as_str() } else { "" };
        let key = |win: &Win| {
            frame_key.clone().map(|mut h| {
                (pos, w_help).hash(&mut h);
                // The pointer only matters over the pressed widget (Ui::state, draw_keypad).
                hash_debug(&mut h, &(w_pressed, w_pressed.is_some() && w_pressed == w_hover));
                win_key(win, &mut h);
                h.finish()
            })
        };
        let before = key(&st.stack[wi]);
        if let Some(dr) = st.drawn.get(li).filter(|dr| before.is_some() && dr.key == before) {
            // Nothing it reads has changed: the layer keeps its image and the hit rectangles that drawing made.
            let l = &st.win_layers[li];
            crate::hud::set_filter(images, &l.img, s.max(1), d);
            show(l, pos, (ww, wh), d, sf, nodes);
            if is_top {
                hits = dr.hits.clone();
                if crate::narrate::on() {
                    said = dr.canvas.as_ref().map(|c| crate::narrate::moved(&c.said, pos).collect()).unwrap_or_default();
                }
            }
            continue;
        }
        let mut layer_hits: Vec<(W, Rect, bool)> = Vec::new();
        let focus = st.stack[wi].focus;
        let canvas = match st.drawn.get_mut(li).and_then(|dr| dr.canvas.take()) {
            Some(mut c) => {
                c.reset(ww, wh, s);
                c
            }
            None => Canvas::new(ww, wh, s),
        };
        let mut ui = Ui {
            c: canvas,
            hud: &mut *hud,
            assets: &mut *assets,
            f: fonts,
            o: pos,
            hits: &mut layer_hits,
            pressed: w_pressed,
            hover: w_hover,
            focus,
        };
        draw_win(&mut ui, &mut st.stack[wi], fonts, w_help, waiting, wi > first);
        let Ui { c, .. } = ui;
        if is_top && crate::narrate::on() {
            said = crate::narrate::moved(&c.said, pos).collect();
        }
        place(&mut st.win_layers[li], &c, pos, d, sf, images, layers, nodes);
        if let Some(dr) = st.drawn.get_mut(li) {
            // A drawing that changed the window (a scroll clamped, a snapshot loaded) isn't kept: the next frame
            // draws again from what it left.
            dr.key = before.filter(|&k| key(&st.stack[wi]) == Some(k));
            dr.hits.clone_from(&layer_hits);
            dr.canvas = Some(c);
        }
        if is_top {
            hits = layer_hits;
        }
    }
    for li in (st.stack.len() - first)..n_layers {
        if let Ok((_, mut v, _)) = nodes.get_mut(st.win_layers[li].e) {
            v.set_if_neq(Visibility::Hidden);
        }
    }
    if crate::narrate::on() {
        narrate_window(&st.stack[top_i], &help, &said, &hits, hover_w);
    }
    // A message box keeps the clicks to itself.
    st.hits = hits;
    // Controller snap-to targets: the widgets you click, not the frame, title bar or scroll tracks.
    crate::snap::offer(
        crate::snap::LAYER_MENU,
        crate::snap::Map { s: d, ox: 0, oy: 0, sf },
        st.hits.iter().filter(|h| h.2 && !matches!(h.0, W::Win | W::Title | W::ScrollTrack(_))).map(|h| h.1),
    );
}

/// Read Aloud (narrate.rs): the top window's title, its focused row or button and help line, and a box's message.
fn narrate_window(w: &Win, help: &str, said: &[crate::narrate::Said], hits: &[(W, Rect, bool)], hover: Option<W>) {
    let rect = |k: W| hits.iter().find(|h| h.0 == k).map(|h| h.1);
    let read = |k: W| rect(k).map(|r| crate::narrate::text_in(said, r)).unwrap_or_default();
    // (A list's selected row, whatever the list's number; 50 is an open drop-down.)
    let row = |i: usize| hits.iter().find(|h| matches!(h.0, W::Row(l, r) if l != 50 && r == i)).map(|h| crate::narrate::text_in(said, h.1)).unwrap_or_default();
    let button = |k: Option<W>| k.filter(|k| !matches!(k, W::Win | W::Title | W::ScrollTrack(_) | W::ScrollUp(_) | W::ScrollDown(_))).map(read).unwrap_or_default();
    let (mut focus, mut body) = (String::new(), Vec::new());
    match (&w.body, w.focus) {
        (Body::Enhance(en), _) if !matches!(hover, Some(W::Act(_))) => {
            focus = match en.sel {
                Some(Row::Item(i)) => format!("{}, {}", split_group(&en.items[i].label).1, Enhance::value_text(&en.items[i])),
                Some(Row::Group(g)) => {
                    let name = en.groups().get(g).cloned().unwrap_or_default();
                    format!("{name}, {}", if en.open.contains(&name) { "open" } else { "closed" })
                }
                Some(Row::Master) => format!("Classic or Modern, {}", if en.modern { "Modern" } else { "Classic" }),
                None => String::new(),
            };
        }
        (Body::Choices { choices }, Some(W::ChoiceBtn(i) | W::ChoiceVal(i) | W::Slider(i))) => {
            if let Some(c) = choices.get(i as usize) {
                focus = format!("{}, {}", c.label, c.value_text());
            }
        }
        (Body::Keys(k), _) if !matches!(hover, Some(W::Act(_))) => focus = k.sel.map(row).unwrap_or_default(),
        (Body::SaveLoad(s), _) if !matches!(hover, Some(W::Act(_))) => focus = s.sel.map(row).unwrap_or_default(),
        _ => {}
    }
    if focus.is_empty() {
        focus = button(hover);
    }
    if focus.is_empty() {
        focus = button(w.focus);
    }
    match &w.body {
        Body::Msg(m) => body.push(m.text.clone()),
        Body::Welcome(_) => body.extend(crate::welcome::TEXT.split("\n\n").map(str::to_string)),
        _ => {}
    }
    crate::narrate::page(crate::narrate::Page { layer: 3, title: w.f.title.clone(), focus, help: help.to_string(), body, all: crate::narrate::text_outside(said, &[]) });
}

/// Cursor: the same DeusExCursor2 as the in-game screens (ours: the original menus used Cursor1).
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_cursor(
    st: &mut Menus,
    hud: &mut ClassicHud,
    assets: &mut RuntimeAssets,
    images: &mut Assets<Image>,
    layers: &mut Assets<HudLayer>,
    nodes: &mut Query<(&mut bevy::ui::Node, &mut Visibility, &MaterialNode<HudLayer>), Without<MenuBackdrop>>,
    window: &Window,
    view: View,
    lean: bool,
) {
    let View { s, d, sf, mouse, .. } = view;
    if let Some(cl) = st.cursor.as_mut() {
        let at = (mouse.0 - 32, mouse.1 - 32);
        let shown = window.cursor_position().is_some();
        // Lean Updates: its image (the blurred shadow too) is drawn once per scale and theme, then only moved; a
        // hidden cursor is left alone.
        let cursor_key = (s, m_col(12));
        if lean && !shown {
            if let Ok((_, mut v, _)) = nodes.get_mut(cl.e) {
                if *v != Visibility::Hidden {
                    *v = Visibility::Hidden;
                }
            }
        } else if lean && st.cursor_drawn == Some(cursor_key) {
            crate::hud::set_filter(images, &cl.img, s.max(1), d);
            show(cl, at, (64, 64), d, sf, nodes);
        } else {
            let mut cc = Canvas::new(64, 64, s);
            if let Some(tx) = hud.ui(assets, "DeusExCursor2") {
                cc.drop_shadow(0, 0, &tx, (2.0, 2.5), 2.5, 0.6);
                cc.texture(0, 0, 64, 64, 0, 0, &tx, Style::Masked, m_col(12));
            }
            place(cl, &cc, at, d, sf, images, layers, nodes);
            if lean {
                st.cursor_drawn = Some(cursor_key);
            }
            if !shown {
                if let Ok((_, mut v, _)) = nodes.get_mut(cl.e) {
                    *v = Visibility::Hidden;
                }
            }
        }
    }
}

/// The multiplayer screen's connection line, in an info box in the well under the buttons.
pub(super) fn draw_menu_note(u: &mut Ui<W>, x: i32, w: i32, y: i32, text: &str, cx: i32, cy: i32) {
    let (bx, by, bw) = (cx + x + 12, cy + y + 4, w - 24);
    info_button(u, bx, by, bw, "", m_btn(0));
    let f = u.f.small.clone();
    u.c.set_clip(Some((bx + 4, by, bw - 14, 19)));
    u.c.text(&f, bx + 2, by + 1, bw - 12, 18, HAlign::Center, VAlign::Center, m_col(8), text);
    u.c.set_clip(None);
}
