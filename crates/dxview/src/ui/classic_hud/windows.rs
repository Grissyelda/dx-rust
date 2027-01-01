//! The HUD's windows: when each is redrawn and where it goes.

use super::*;

/// The mission start text (classic_hud::start_text) typing on: its font, state, the typed lines and the window size.
#[allow(clippy::type_complexity)]
pub(super) fn start_text_window(
    hud: &mut ClassicHud,
    assets: &mut RuntimeAssets,
    dt: f32,
) -> (Option<Arc<UiFont>>, Option<(String, f32, f32)>, Vec<String>, i32, i32) {
    // Mission start text: one character a frame in the original (PrintNextCharacter per Tick); here 40 a second,
    // then 5 s (displayTime) before it hides.
    let start_font = hud.font(assets, "DeusExUI.FontLocation");
    let start = {
        let mut g = START.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((msg, shown, left)) = g.as_mut() {
            let n = msg.chars().count() as f32;
            if *shown < n {
                *shown = (*shown + dt * 40.0).min(n);
            } else {
                *left -= dt;
            }
            if *left <= 0.0 {
                *g = None;
            }
        }
        g.clone()
    };
    let start_lines: Vec<String> = match (&start, &start_font) {
        (Some((msg, shown, _)), Some(f)) => {
            let typed: String = msg.chars().take(*shown as usize).collect();
            let all = crate::uicanvas::wrap(f, &msg.replace("|n", "\n"), 500);
            // Lay out the whole message (the window is sized for it), show the typed part.
            let mut left = typed.replace("|n", "").chars().count();
            all.iter()
                .map(|l| {
                    let k = l.chars().count().min(left);
                    left -= k;
                    l.chars().take(k).collect()
                })
                .collect()
        }
        _ => Vec::new(),
    };
    let (start_w, start_h) = match (&start, &start_font) {
        (Some((msg, ..)), Some(f)) => {
            let all = crate::uicanvas::wrap(f, &msg.replace("|n", "\n"), 500);
            (all.iter().map(|l| f.width(l)).max().unwrap_or(0) + 2, all.len() as i32 * f.height + 2)
        }
        _ => (1, 1),
    };
    (start_font, start, start_lines, start_w, start_h)
}

/// HUDInformationDisplay's text: (text id, font, wrapped paragraphs, width, height).
#[allow(clippy::type_complexity)]
pub(super) fn info_window(
    hud: &mut ClassicHud,
    assets: &mut RuntimeAssets,
    sw: i32,
    sh: i32,
) -> (Option<u64>, Option<Arc<UiFont>>, Vec<(u8, [u8; 3], Vec<String>)>, i32, i32) {
    // Accessibility's Reading Size, as far as the text still fits between the InfoLink and the belt.
    let want = crate::access::reading_scale();
    for k in [2.0f32, 1.5].into_iter().filter(|k| *k <= want) {
        let w = info_window_at(hud, assets, sw, k);
        if w.4 <= sh - 160 {
            return w;
        }
    }
    info_window_at(hud, assets, sw, 1.0)
}

#[allow(clippy::type_complexity)]
fn info_window_at(
    hud: &mut ClassicHud,
    assets: &mut RuntimeAssets,
    sw: i32,
    size: f32,
) -> (Option<u64>, Option<Arc<UiFont>>, Vec<(u8, [u8; 3], Vec<String>)>, i32, i32) {
    // HUDInformationDisplay (DeusExHUD.ConfigurationChanged): as wide as its longest paragraph, at most
    // Min(width - 170, 800), the paragraphs word-wrapped to that; centred between the InfoLink and the belt.
    let info = crate::info::shown();
    let info_font = hud.font(assets, crate::access::sized_font("FontMenuSmall_DS", size));
    // The Nameless Mod's <B> windows use its boldFont (FontMenuHeaders); bit 0x10 of the alignment byte marks them.
    let bold_font = if info.as_ref().is_some_and(|(_, p)| p.iter().any(|p| p.bold)) {
        hud.font(assets, crate::access::sized_font("FontMenuHeaders", size))
    } else {
        None
    };
    let font_of = |bold: bool| if bold { bold_font.as_ref().or(info_font.as_ref()) } else { info_font.as_ref() };
    let info_lines: Vec<(u8, [u8; 3], Vec<String>)> = match (&info, &info_font) {
        (Some((_, paras)), Some(_)) => {
            let max_w = (sw - 170).min(800);
            let pref = paras.iter().map(|p| font_of(p.bold).map_or(0, |f| f.width(&p.text))).max().unwrap_or(0) + INFO_SIDE * 2;
            let inner = pref.min(max_w) - INFO_SIDE * 2;
            paras
                .iter()
                .map(|p| {
                    let f = font_of(p.bold).unwrap();
                    let l = if p.text.is_empty() { vec![String::new()] } else { crate::uicanvas::wrap(f, &p.text, inner.max(1)) };
                    (p.align | if p.bold { 0x10 } else { 0 }, p.color, l)
                })
                .collect()
        }
        _ => Vec::new(),
    };
    let (info_w, info_h) = match (&info, &info_font) {
        (Some((_, paras)), Some(f)) => {
            let max_w = (sw - 170).min(800);
            let pref = paras.iter().map(|p| font_of(p.bold).map_or(0, |f| f.width(&p.text))).max().unwrap_or(0) + INFO_SIDE * 2;
            let body: i32 = info_lines
                .iter()
                .map(|l| l.2.len() as i32 * font_of(l.0 & 0x10 != 0).map_or(f.height, |f| f.height))
                .sum();
            let body_h = (body + INFO_TOP + INFO_BOTTOM).max(INFO_MIN_H);
            // TNMInformationDevices' page hints sit 10 units under the window.
            let foot = crate::info::footer().map_or(0, |ft| footer_height(f, &ft, pref.min(max_w)));
            (pref.min(max_w), body_h + foot)
        }
        _ => (1, 1),
    };
    (info.as_ref().map(|i| i.0), info_font, info_lines, info_w, info_h)
}

/// Windows whose CPU redraw is big (large canvases, lots of text): at most one of them is redrawn a frame.
/// Win::InfoLinkFace's bit in a shown mask.
pub(super) fn face_bit() -> usize {
    Win::ALL.iter().position(|w| *w == Win::InfoLinkFace).unwrap_or(0)
}

pub(super) fn heavy(w: Win) -> bool {
    matches!(
        w,
        Win::InfoLink | Win::ConFirst | Win::ConUpper | Win::ConLower | Win::Bark | Win::Info | Win::Log | Win::Start | Win::Debug
    )
}

/// The most frames a heavy window's redraw waits for its turn.
pub(super) const HEAVY_WAIT: u8 = 2;

/// A hidden window keeps its last image: its node is hidden (and out of layout with Lean Updates).
pub(super) fn hide_window(nodes: &mut Query<(&HudWindow, &mut Node, &mut Visibility, &MaterialNode<HudLayer>)>, w: Win) {
    // Hidden windows keep their last image: no canvas, no upload (a hidden ConLower alone was a
    // screen-wide f32 canvas allocated, cleared and converted every frame).
    for (hw, mut node, mut vis, _) in nodes.iter_mut() {
        if hw.0 == w {
            vis.set_if_neq(Visibility::Hidden);
            // Lean Updates: out of Bevy's layout too (Visibility keeps a node in it).
            if crate::perf::lean_updates() && node.display != Display::None {
                node.display = Display::None;
            }
        }
    }
}

/// What a window that only changes with its inputs is drawn from (None = redrawn every frame). The hit display's
/// colours tick here (BodyPart.color), so they are worked out before the redraw check.
#[allow(clippy::too_many_arguments)]
pub(super) fn window_key(
    w: Win,
    f: &HudFrame,
    snap: &Snapshot,
    hud: &mut ClassicHud,
    inv: &PlayerInventory,
    ww: i32,
    wh: i32,
    y: i32,
    dt: f32,
) -> Option<u64> {
    let HudFrame { s, sw, face_split, ref con, info_id, ref stay_msg, ref fps_text, ref debug_lines, ref net_lines, ref cap_lines, ref goal_lines, ref log_lines, .. } = *f;
    match w {
        // With the portrait on a window of its own, the InfoLink changes only with its text.
        Win::InfoLink if face_split => con.link.as_ref().map(|l| {
            hkey(&(
                &l.name,
                l.name_visible,
                &l.queued,
                l.show_icon,
                &l.text,
                l.typed,
                crate::conui::infolink_cursor_shown(l),
                (ww, wh, s),
            ))
        }),
        Win::Belt => {
            // Hashed field by field (no formatted copies of the items).
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            inv.0.belt.hash(&mut h);
            inv.0.big_belt.hash(&mut h);
            snap.mods.len().hash(&mut h);
            crate::settings::generation().hash(&mut h);
            for &i in inv.0.belt.iter().flatten() {
                if let Some(it) = inv.0.items.get(i) {
                    (&it.def.class, &it.def.name, &it.def.belt_name, &it.def.icon, it.count, it.uid, &it.data).hash(&mut h);
                }
            }
            snap.held.as_ref().map(|v| (&v.class, &v.ammo_class, v.loaded)).hash(&mut h);
            snap.pending.hash(&mut h);
            crate::hud3d::held().hash(&mut h);
            // The loaded-ammo map in any order.
            snap.loaded_ammo.iter().fold(0u64, |a, kv| a ^ hkey(&kv)).hash(&mut h);
            inv.0.ammo.hash(&mut h);
            (ww, wh, s).hash(&mut h);
            Some(h.finish())
        }
        Win::Info => Some(hkey(&(info_id, ww, wh, s))),
        Win::Msg => Some(hkey(&(stay_msg, ww, wh, s))),
        Win::Fps => Some(hkey(&(fps_text, ww, wh, s))),
        Win::Debug => Some(hkey(&(debug_lines, ww, wh, s))),
        Win::Net => Some(hkey(&(net_lines, ww, wh, s))),
        Win::Captions => Some(hkey(&(cap_lines, ww, wh, s))),
        Win::Goals => Some(hkey(&(goal_lines, crate::menuui::h_col(7), ww, wh, s))),
        Win::Radish => Some(hkey(&(crate::radish::hud_state(snap.breath), ww, wh, s))),
        Win::ChallengeTimer => Some(hkey(&(
            crate::tnmbonus::timer().map(|t| (t.0 as i32, t.1 as i32, t.2 as i32, t.3 && (crate::tnmbonus::clock() % 1.0) >= 0.75)),
            ww,
            wh,
            s,
        ))),
        Win::Invader => Some(hkey(&(crate::tnmbonus::banner(), crate::tnminvasion::banner(hud_now()), ww, wh, s))),
        Win::RadishWeapon => Some(hkey(&(crate::radish::weapon_shown(), ww, wh, s))),
        Win::ConCursor => Some(hkey(&(ww, wh, s))),
        // The ammo display changes with the gun, its rounds, the pool and the lock line.
        Win::Ammo => {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            if let Some(v) = snap.held.as_ref() {
                (&v.class, &v.ammo_class, v.reload_count, v.loaded, v.reloading, v.can_track, v.item).hash(&mut h);
            }
            inv.0.ammo.hash(&mut h);
            (&snap.lock_text, snap.lock_color).hash(&mut h);
            (ww, wh, s).hash(&mut h);
            Some(h.finish())
        }
        // The log: its lines and the age of the newest (fades by the second).
        Win::Log => {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            log_lines.hash(&mut h);
            (ww, wh, s).hash(&mut h);
            Some(h.finish())
        }
        // The hit display only changes with its colours and bars.
        Win::Hit => {
            let cols: [Rgb; 6] = std::array::from_fn(|i| hud.parts[i].color(dt, snap.parts[i]));
            hud.hit_cols = cols;
            let blink = snap.breath.is_some_and(|b| b < 0.1) && snap.swim_time % 0.5 > 0.25;
            Some(hkey(&(
                cols,
                (snap.energy.clamp(0.0, 100.0) * 0.55) as i32,
                snap.breath.map(|b| (b.clamp(0.0, 1.0) * 55.0) as i32),
                snap.stamina.map(|b| (b.clamp(0.0, 1.0) * 55.0) as i32),
                blink,
                crate::hud3d::body().map(|b| b.0),
                (ww, wh, s),
            )))
        }
        // The compass only changes when the tick strip moves a pixel.
        Win::Compass => Some(hkey(&(compass_positions(snap.yaw, hud.true_north.unwrap_or(0)), (ww, wh, s)))),
        Win::Active => {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            snap.augs.hash(&mut h);
            for (c, f) in &snap.items {
                (c, (f * 1000.0) as i32).hash(&mut h);
            }
            (ww, wh, s).hash(&mut h);
            Some(h.finish())
        }
        // Lean Updates: the conversation windows (a cut scene is all conversation). The upper one is only its
        // background; the lower one is the speaker, the line and the choices, where the letterbox puts it (the
        // choice rows for the mouse stay as last drawn).
        Win::ConUpper if crate::perf::lean_updates() => Some(hkey(&(ww, wh, s))),
        Win::ConLower if crate::perf::lean_updates() => {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            (ww, wh, s, y, sw).hash(&mut h);
            con.play.as_ref().map(|p| (&p.name, &p.text, p.player_line, p.forced, &p.choices, p.focus, p.locked)).hash(&mut h);
            crate::gamepad::pad_in_use().hash(&mut h);
            std::mem::discriminant(&crate::gamepad::glyph_kind()).hash(&mut h);
            Some(h.finish())
        }
        _ => None,
    }
}

/// A fresh canvas for a window (the split InfoLink starts from its cached frame).
pub(super) fn window_canvas(hud: &mut ClassicHud, assets: &mut RuntimeAssets, w: Win, f: &HudFrame, ww: i32, wh: i32) -> Canvas {
    let s = f.s;
    if w == Win::InfoLink && f.face_split {
        let fk = hkey(&(ww, wh, s, crate::settings::generation(), crate::uicanvas::hd_epoch()));
        if hud.infolink_frame.as_ref().map(|f| f.0) != Some(fk) {
            let mut frame = Canvas::new(ww, wh, s);
            crate::conui::draw_infolink_frame(hud, assets, &mut frame);
            hud.infolink_frame = Some((fk, frame));
        }
        hud.infolink_frame.as_ref().map_or_else(|| Canvas::new(ww, wh, s), |f| f.1.clone())
    } else {
        Canvas::new(ww, wh, s)
    }
}

/// Draw one window's picture into its canvas.
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_window(
    w: Win,
    hud: &mut ClassicHud,
    assets: &mut RuntimeAssets,
    canvas: &mut Canvas,
    f: &HudFrame,
    snap: &Snapshot,
    inv: &PlayerInventory,
    tiny: Option<&UiFont>,
    (ww, wh, y): (i32, i32, i32),
    dt: f32,
) {
    let HudFrame {
        sw,
        sh,
        ref con,
        face_split,
        ref rec_head,
        ref rec_small,
        ref start_font,
        ref start_lines,
        ref info_font,
        ref info_lines,
        ref stay_msg,
        ref msg_font,
        ref fps_text,
        ref debug_lines,
        ref net_lines, ref cap_lines, ref goal_lines,
        ref log_font,
        ref log_lines,
        ..
    } = *f;
    match w {
        Win::Hit => draw_hit(hud, assets, canvas, tiny, snap, dt),
        Win::Compass => draw_compass(hud, assets, canvas, snap),
        Win::Ammo => draw_ammo(hud, assets, canvas, tiny, snap, inv),
        Win::Belt => draw_belt(hud, assets, canvas, tiny, snap, inv),
        Win::Log => draw_log(hud, assets, canvas, log_font.as_deref(), log_lines),
        Win::Damage => draw_damage(hud, assets, canvas),
        Win::Received => {
            if let (Some(h), Some(sm)) = (rec_head, rec_small) {
                draw_received(hud, assets, canvas, h, sm);
            }
        }
        Win::Active => draw_active(
            hud,
            assets,
            canvas,
            tiny,
            snap,
            sh - Win::Belt.size().1,
        ),
        Win::InfoLink => {
            if let Some(l) = &con.link {
                if face_split {
                    crate::conui::draw_infolink_contents(hud, assets, canvas, l, false);
                } else {
                    crate::conui::draw_infolink(hud, assets, canvas, l, true);
                }
            }
        }
        Win::InfoLinkFace => {
            if let Some(l) = &con.link {
                crate::conui::draw_infolink_face(hud, assets, canvas, l, 0, 0);
            }
        }
        Win::ConFirst => {
            if let Some(p) = &con.play {
                crate::conui::draw_first(hud, assets, canvas, p);
            }
        }
        Win::ConUpper => crate::conui::draw_upper(hud, assets, canvas),
        Win::Bark => crate::conui::draw_barks(hud, assets, canvas, &con.barks),
        Win::ConCursor => crate::inventory_screen::cursor_with_shadow(hud, assets, canvas),
        Win::Start => {
            if let Some(f) = start_font {
                for (i, l) in start_lines.iter().enumerate() {
                    let y = i as i32 * f.height;
                    canvas.text(f, 2, y + 2, ww, f.height, HAlign::Left, VAlign::Top, [0, 0, 0], l);
                    canvas.text(f, 0, y, ww, f.height, HAlign::Left, VAlign::Top, [255, 255, 255], l);
                }
            }
        }
        Win::Info => draw_info(hud, assets, canvas, info_font.as_deref(), info_lines),
        Win::Fps => {
            if let (Some(f), Some(t)) = (msg_font, fps_text) {
                canvas.text(f, 1, 1, ww, f.height, HAlign::Left, VAlign::Top, [0, 0, 0], t);
                canvas.text(f, 0, 0, ww, f.height, HAlign::Left, VAlign::Top, [255, 242, 140], t);
            }
        }
        Win::Debug => {
            if let Some(f) = msg_font {
                for (i, l) in debug_lines.iter().enumerate() {
                    let y = i as i32 * f.height;
                    canvas.text(f, 1, y + 1, ww, f.height, HAlign::Left, VAlign::Top, [0, 0, 0], l);
                    canvas.text(f, 0, y, ww, f.height, HAlign::Left, VAlign::Top, [220, 255, 220], l);
                }
            }
        }
        Win::Radish => draw_radish(hud, assets, canvas, snap),
        Win::ChallengeTimer => draw_challenge_timer(hud, assets, canvas),
        Win::Invader => draw_invader(hud, assets, canvas),
        Win::RadishWeapon => draw_radish_weapon(hud, assets, canvas),
        Win::Net => {
            if let Some(f) = msg_font {
                for (i, (l, c)) in net_lines.iter().enumerate() {
                    let y = i as i32 * (f.height + 1);
                    let x = (ww - f.width(l).min(ww)) / 2;
                    canvas.text(f, x + 1, y + 1, ww, f.height, HAlign::Left, VAlign::Top, [0, 0, 0], l);
                    canvas.text(f, x, y, ww, f.height, HAlign::Left, VAlign::Top, *c, l);
                }
            }
        }
        Win::Captions => {
            canvas.shade(0, 0, ww, wh, crate::access::subtitle_backing().max(0.45));
            if let Some(f) = hud.font(assets, crate::access::subtitle_font("FontMenuSmall_DS")) {
                for (i, (l, c)) in cap_lines.iter().enumerate() {
                    canvas.text(&f, 8, 4 + i as i32 * (f.height + 1), ww, f.height, HAlign::Left, VAlign::Top, *c, l);
                }
            }
        }
        Win::Goals => {
            canvas.shade(0, 0, ww, wh, 0.4);
            if let Some(f) = hud.font(assets, crate::access::reading_font("FontMenuSmall_DS")) {
                for (i, (l, _)) in goal_lines.iter().enumerate() {
                    canvas.text(&f, 6, 4 + i as i32 * f.height, ww, f.height, HAlign::Left, VAlign::Top, crate::menuui::h_col(7), l);
                }
            }
        }
        Win::Msg => {
            if let (Some(f), Some(t)) = (msg_font, stay_msg) {
                canvas.text(f, 2, 2, ww, f.height, HAlign::Left, VAlign::Top, [0, 0, 0], t);
                canvas.text(f, 0, 0, ww, f.height, HAlign::Left, VAlign::Top, [255, 255, 255], t);
            }
        }
        Win::ConLower => {
            crate::conui::LOWER_Y.store(y, std::sync::atomic::Ordering::Relaxed);
            if let Some(p) = &con.play {
                crate::conui::draw_lower(hud, assets, canvas, p, sw);
            } else {
                // CinematicWindow: the letterbox alone.
                canvas.fill(0, 0, ww, wh, crate::uicanvas::Style::Normal, [0, 0, 0]);
            }
        }
    }
}

/// Upload a redrawn window: a resized image is rebuilt (and its material marked changed), changed pixels copied in.
#[allow(clippy::too_many_arguments)]
pub(super) fn upload_window(
    hud: &mut ClassicHud,
    images: &mut Assets<Image>,
    nodes: &mut Query<(&HudWindow, &mut Node, &mut Visibility, &MaterialNode<HudLayer>)>,
    layers: &mut Assets<HudLayer>,
    w: Win,
    canvas: Canvas,
    ww: i32,
    wh: i32,
    s: i32,
) {
    let bytes = canvas.to_rgba8();
    let (handle, size) = hud.images.get(&w).cloned().unwrap();
    let want_size = ww * 100000 + wh * 10 + s;
    if size != want_size {
        if let Some(mut img) = images.get_mut(&handle) {
            *img = blank_image((ww * s) as u32, (wh * s) as u32);
        }
        hud.images.insert(w, (handle.clone(), want_size));
        hud.last.remove(&w);
        // A resized image is a new GPU texture; the material's bind group still points at the old one
        // until the material itself is marked changed.
        for (hw, _, _, mat) in nodes.iter() {
            if hw.0 == w {
                if let Some(m) = layers.get_mut(&mat.0) {
                    m.into_inner();
                }
            }
        }
    }
    if hud.last.get(&w) != Some(&bytes) {
        if let Some(mut img) = images.get_mut(&handle) {
            match &mut img.data {
                Some(d) if d.len() == bytes.len() => d.copy_from_slice(&bytes),
                d => *d = Some(bytes.clone()),
            }
        }
        hud.last.insert(w, bytes);
    }
}

/// Show a window's node, sized about the screen corner it sits nearest (HUD part size), at its opacity.
#[allow(clippy::too_many_arguments)]
pub(super) fn place_window(
    nodes: &mut Query<(&HudWindow, &mut Node, &mut Visibility, &MaterialNode<HudLayer>)>,
    layers: &mut Assets<HudLayer>,
    w: Win,
    visible: bool,
    (x, y, ww, wh): (i32, i32, i32, i32),
    k: f32,
    alpha: f32,
    f: &HudFrame,
    window: &Window,
) {
    let (s, sw, sh) = (f.s, f.sw, f.sh);
    for (hw, mut node, mut vis, mat) in nodes.iter_mut() {
        if hw.0 != w {
            continue;
        }
        let want = if visible {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        if *vis != want {
            *vis = want;
        }
        // Back in layout when shown (a parked window is Display::None).
        if node.display != Display::Flex {
            node.display = Display::Flex;
        }
        // Sized about the screen corner it sits nearest.
        let (sx, sy) = if k == 1.0 {
            (x as f32, y as f32)
        } else {
            let fx = if x * 2 + ww < sw { x as f32 } else { (x + ww) as f32 - ww as f32 * k };
            let fy = if y * 2 + wh < sh { y as f32 } else { (y + wh) as f32 - wh as f32 * k };
            (fx, fy)
        };
        let lf = |v: f32| v * s as f32 / window.scale_factor();
        // Touch: where the window is, for taps on the HUD (touch.rs).
        if hw.0 == w {
            let name = match w {
                Win::Hit => Some("Hit"),
                Win::Compass => Some("Compass"),
                Win::Ammo => Some("Ammo"),
                Win::Belt => Some("Belt"),
                Win::Log => Some("Log"),
                Win::Active => Some("Active"),
                _ => None,
            };
            if let Some(n) = name {
                let r = Rect::new(lf(sx), lf(sy), lf(sx + ww as f32 * k), lf(sy + wh as f32 * k));
                crate::touch::note_hud(n, visible.then_some(r), lf(k));
            }
        }
        let (l, t, wd, ht) = (
            Val::Px(lf(sx)),
            Val::Px(lf(sy)),
            Val::Px(lf(ww as f32 * k)),
            Val::Px(lf(wh as f32 * k)),
        );
        if layers.get(&mat.0).is_some_and(|m| m.gamma.y != alpha) {
            if let Some(mut m) = layers.get_mut(&mat.0) {
                m.gamma.y = alpha;
            }
        }
        if node.left != l || node.top != t || node.width != wd || node.height != ht {
            node.left = l;
            node.top = t;
            node.width = wd;
            node.height = ht;
        }
    }
}

/// The HUD parts that can be customised: (window, settings key part, label).
pub const HUD_PARTS: &[(&str, &str)] = &[
    ("Hit", "Health Display"),
    ("Compass", "Compass"),
    ("Ammo", "Ammo Display"),
    ("Belt", "Object Belt"),
    ("Log", "Message Log"),
    ("Active", "Augmentations / Active Items"),
    ("Damage", "Damage Indicators"),
];

/// Size and opacity choices (index 0 = as the original).
pub const HUD_SIZES: [(&str, f32); 6] = [("100%", 1.0), ("50%", 0.5), ("75%", 0.75), ("125%", 1.25), ("150%", 1.5), ("200%", 2.0)];

pub const HUD_FADES: [(&str, f32); 4] = [("100%", 1.0), ("75%", 0.75), ("50%", 0.5), ("25%", 0.25)];

/// (shown, size, opacity) of a HUD window: settings HUD_<Part>_Hide / _Size / _Fade (the seven parts' values
/// are looked up again only when the settings change).
pub(super) fn hud_part(w: Win) -> (bool, f32, f32) {
    static CACHE: std::sync::Mutex<(u64, [(bool, f32, f32); 7])> = std::sync::Mutex::new((0, [(true, 1.0, 1.0); 7]));
    let slot = match w {
        Win::Hit => 0,
        Win::Compass => 1,
        Win::Ammo => 2,
        Win::Belt => 3,
        Win::Log => 4,
        Win::Active => 5,
        Win::Damage => 6,
        // Subtitle Size: the InfoLink (a fixed window of typed text) grows whole.
        Win::InfoLink | Win::InfoLinkFace => return (true, crate::access::subtitle_scale(), 1.0),
        _ => return (true, 1.0, 1.0),
    };
    let gen = crate::settings::generation();
    let mut c = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if c.0 != gen {
        c.0 = gen;
        for (i, part) in [Win::Hit, Win::Compass, Win::Ammo, Win::Belt, Win::Log, Win::Active, Win::Damage].into_iter().enumerate() {
            c.1[i] = hud_part_lookup(part);
        }
    }
    c.1[slot]
}

pub(super) fn hud_part_lookup(w: Win) -> (bool, f32, f32) {
    let key = match w {
        Win::Hit => "Hit",
        Win::Compass => "Compass",
        Win::Ammo => "Ammo",
        Win::Belt => "Belt",
        Win::Log => "Log",
        Win::Active => "Active",
        Win::Damage => "Damage",
        _ => return (true, 1.0, 1.0),
    };
    let g = |n: &str| crate::settings::get(&format!("HUD_{key}_{n}")).round() as usize;
    (
        g("Hide") == 0,
        HUD_SIZES.get(g("Size")).map_or(1.0, |v| v.1),
        HUD_FADES.get(g("Fade")).map_or(1.0, |v| v.1),
    )
}
