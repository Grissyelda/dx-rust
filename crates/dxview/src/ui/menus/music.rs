//! The music player window.

use super::*;

// ------------------------------------------------------------------------------------------------ music player

/// tnmPlayMusicWindow / tnmJukeboxWindow (jukebox.rs): a ToolWindow on the stack.
#[derive(Clone, Debug)]
pub(super) struct JukeView {
    pub(super) unlocked_only: bool,
    pub(super) songs: Vec<crate::jukebox::Song>,
    pub(super) lay: crate::jukebox::Layout,
    /// Rows shown (indices into songs), sorted by the shown name.
    pub(super) rows: Vec<usize>,
    pub(super) cd: bool,
    pub(super) sel: Option<usize>,
    pub(super) scroll: i32,
    /// Now playing: (name, musician), and the song's clock (seconds in, real time it was at that).
    pub(super) now: Option<(String, String)>,
    pub(super) clock: Option<(f32, f64)>,
}

pub(super) const JUKE_W: i32 = 370;

pub(super) const JUKE_H: i32 = 430;

pub(super) fn juke_view(assets: &mut RuntimeAssets, unlocked_only: bool) -> JukeView {
    let mut v = JukeView {
        unlocked_only,
        songs: crate::jukebox::songs(assets),
        lay: crate::jukebox::layout(assets),
        rows: Vec::new(),
        cd: false,
        sel: None,
        scroll: 0,
        now: None,
        clock: None,
    };
    juke_rows(&mut v);
    v
}

/// PopulateSongsList: (the unlocked) rows by name or CD name, sorted.
// uc: tnmPlayMusicWindow.PopulateSongsList, tnmJukeboxWindow.PopulateSongsList
pub(super) fn juke_rows(v: &mut JukeView) {
    let mut rows: Vec<usize> = (0..v.songs.len()).filter(|&i| !v.unlocked_only || crate::jukebox::unlocked(v.songs[i].index)).collect();
    let cd = v.cd;
    let songs = &v.songs;
    rows.sort_by_key(|&i| if cd { songs[i].cd_name.to_lowercase() } else { songs[i].name.to_lowercase() });
    v.rows = rows;
    v.sel = None;
}

pub(super) fn juke_name(v: &JukeView, i: usize) -> String {
    if v.cd {
        v.songs[i].cd_name.clone()
    } else {
        v.songs[i].name.clone()
    }
}

/// The playing song's position (GetCurrentSongPosition).
pub(super) fn juke_pos(v: &JukeView, now: f64) -> f32 {
    v.clock.map_or(0.0, |(at, t0)| at + (now - t0) as f32)
}

/// PlaySong(row, StartPos): with StartPos -10 the song starts over with a fade, else at StartPos (no less than 0).
pub(super) fn juke_play(v: &mut JukeView, row: usize, start: Option<f32>, now: f64) {
    let Some(&i) = v.rows.get(row) else { return };
    let s = v.songs[i].clone();
    v.now = Some((juke_name(v, i), s.musician.clone()));
    let at = start.unwrap_or(0.0).max(0.0);
    let intro = if s.intro.eq_ignore_ascii_case("Blank.ogg") { String::new() } else { s.intro.clone() };
    crate::sound::juke(crate::sound::JukeReq::Play(intro, s.file.clone(), at));
    v.clock = Some((at, now));
}

/// ButtonActivated for a tool button (by its variable name).
// uc: tnmPlayMusicWindow.ButtonActivated
pub(super) fn juke_button(v: &mut JukeView, var: &str, now: f64, acts: &mut Vec<Act>) {
    let sel = v.sel;
    let pos = juke_pos(v, now);
    let set = |kind: &str, v: &JukeView| {
        let Some(&i) = sel.and_then(|r| v.rows.get(r)) else { return };
        let s = &v.songs[i];
        let intro = if s.intro.eq_ignore_ascii_case("Blank.ogg") { String::new() } else { s.intro.clone() };
        let mut f = vec![(format!("{kind}OggFile"), s.file.clone())];
        if kind != "Death" {
            f.push((format!("{kind}IntroOggFile"), intro));
        }
        crate::tnmmode::retrack(f);
    };
    match var {
        "btnPlay" => {
            if let Some(r) = sel {
                juke_play(v, r, None, now);
            }
        }
        "btnClose" => {
            crate::sound::juke(crate::sound::JukeReq::Release);
            acts.push(Act::Pop);
        }
        "btnBack5" => {
            if let Some(r) = sel {
                juke_play(v, r, Some(pos - 5.0), now);
            }
        }
        "btnForward5" => {
            if let Some(r) = sel {
                juke_play(v, r, Some(pos + 5.0), now);
            }
        }
        "btnBackAll" => {
            if let Some(r) = sel {
                juke_play(v, r, Some(0.0), now);
            }
        }
        "btnPause" => {
            crate::sound::juke(crate::sound::JukeReq::Stop);
            v.clock = None;
        }
        "btnSetAmb" => set("Ambient", v),
        "btnSetCombat" => set("Combat", v),
        "btnSetConvo" => set("Conversation", v),
        "btnSetDeath" => set("Death", v),
        _ => {}
    }
}

/// The ToolWindow: grey with its border, the blue title bar (icon, title, close button), the song list in its
/// border, the CD Names box, what's playing, the buttons.
pub(super) fn draw_jukebox(u: &mut Ui<W>, v: &mut JukeView, now: f64) {
    let grey = [192, 192, 192];
    let black = [0, 0, 0];
    u.c.fill(0, 0, JUKE_W, JUKE_H, Style::Normal, grey);
    let tex = |u: &mut Ui<W>, n: &str| u.tex(n);
    // ToolWindowBorder_*: corners, then the edges stretched between them.
    let parts: Vec<Option<std::sync::Arc<crate::uicanvas::UiTex>>> = ["TL", "TR", "BL", "BR", "L", "R", "T", "B"].iter().map(|p| tex(u, &format!("ToolWindowBorder_{p}"))).collect();
    let (lw, th) = (parts[0].as_ref().map_or(2, |t| t.w as i32), parts[0].as_ref().map_or(2, |t| t.h as i32));
    let (rw, bh) = (parts[3].as_ref().map_or(2, |t| t.w as i32), parts[3].as_ref().map_or(2, |t| t.h as i32));
    if let Some(t) = &parts[0] {
        u.c.texture(0, 0, lw, th, 0, 0, t, Style::Normal, WHITE);
    }
    if let Some(t) = &parts[1] {
        u.c.texture(JUKE_W - rw, 0, rw, th, 0, 0, t, Style::Normal, WHITE);
    }
    if let Some(t) = &parts[2] {
        u.c.texture(0, JUKE_H - bh, lw, bh, 0, 0, t, Style::Normal, WHITE);
    }
    if let Some(t) = &parts[3] {
        u.c.texture(JUKE_W - rw, JUKE_H - bh, rw, bh, 0, 0, t, Style::Normal, WHITE);
    }
    if let Some(t) = &parts[4] {
        u.c.texture(0, th, lw, JUKE_H - th - bh, 0, 0, t, Style::Normal, WHITE);
    }
    if let Some(t) = &parts[5] {
        u.c.texture(JUKE_W - rw, th, rw, JUKE_H - th - bh, 0, 0, t, Style::Normal, WHITE);
    }
    if let Some(t) = &parts[6] {
        u.c.texture(lw, 0, JUKE_W - lw - rw, th, 0, 0, t, Style::Normal, WHITE);
    }
    if let Some(t) = &parts[7] {
        u.c.texture(lw, JUKE_H - bh, JUKE_W - lw - rw, bh, 0, 0, t, Style::Normal, WHITE);
    }
    // The container starts inside the border; the title bar sits 2 in, 18 high.
    let (ox, oy) = (lw, th);
    let cw = JUKE_W - lw - rw;
    u.c.fill(ox + 2, oy + 2, cw - 4, 18, Style::Normal, [0, 0, 128]);
    let bold = u.hud.font(u.assets, "FontSansSerif_8_Bold").unwrap_or_else(|| u.f.small.clone());
    let sans = u.hud.font(u.assets, "FontSansSerif_8").unwrap_or_else(|| u.f.small.clone());
    let title_font = u.hud.font(u.assets, "FontMenuTitle").unwrap_or_else(|| u.f.title.clone());
    let small = u.f.small.clone();
    u.icon("DeusExSmallIcon", ox + 4, oy + 3, Style::Masked, WHITE);
    let title = v.lay.title.clone();
    u.c.text(&bold, ox + 2 + 21, oy + 2, cw - 25, 18, HAlign::Left, VAlign::Center, WHITE, &title);
    u.hit(W::Title, (ox + 2, oy + 2, cw - 24, 18), true);
    let close = W::MenuBtn(200);
    let cx_ = ox + cw - 2 - 16 - 2;
    let st = if u.pressed == Some(close) { "Pressed" } else { "Normal" };
    u.draw(&format!("ToolWindowButtonClose_{st}"), cx_, oy + 4, 16, 14, Style::Normal, WHITE);
    u.hit(close, (cx_, oy + 4, 16, 14), true);
    // The song list (CreateToolList(15, 38, 255, 372)) in its ToolWindowListBorder.
    let (lx, ly, lw2, lh) = (ox + 15, oy + 38, 255, 372);
    let lb: Vec<Option<std::sync::Arc<crate::uicanvas::UiTex>>> = ["TL", "TR", "BL", "BR", "L", "R", "T", "B"].iter().map(|p| tex(u, &format!("ToolWindowListBorder_{p}"))).collect();
    let bw = lb[0].as_ref().map_or(2, |t| t.w as i32);
    u.c.fill(lx, ly, lw2, lh, Style::Normal, WHITE);
    for (k, t) in lb.iter().enumerate() {
        let Some(t) = t else { continue };
        let (x, y, w, h) = match k {
            0 => (lx, ly, bw, bw),
            1 => (lx + lw2 - bw, ly, bw, bw),
            2 => (lx, ly + lh - bw, bw, bw),
            3 => (lx + lw2 - bw, ly + lh - bw, bw, bw),
            4 => (lx, ly + bw, bw, lh - 2 * bw),
            5 => (lx + lw2 - bw, ly + bw, bw, lh - 2 * bw),
            6 => (lx + bw, ly, lw2 - 2 * bw, bw),
            _ => (lx + bw, ly + lh - bw, lw2 - 2 * bw, bw),
        };
        u.c.texture(x, y, w, h, 0, 0, t, Style::Normal, WHITE);
    }
    let (ix, iy, iw, ih) = (lx + bw, ly + bw, lw2 - 2 * bw, lh - 2 * bw);
    let rh = sans.height + 2;
    let inner = scrollbar(u, 0, ix, iy, iw, ih, v.rows.len() as i32 * rh, &mut v.scroll);
    u.c.set_clip(Some((ix, iy, inner, ih)));
    for (r, &i) in v.rows.iter().enumerate() {
        let ry = iy + r as i32 * rh - v.scroll;
        if ry + rh <= iy || ry >= iy + ih {
            continue;
        }
        let selected = v.sel == Some(r);
        if selected {
            u.c.fill(ix, ry, inner, rh, Style::Normal, [0, 0, 128]);
        }
        let name = juke_name(v, i);
        u.c.text(&sans, ix + 2, ry, inner - 4, rh, HAlign::Left, VAlign::Center, if selected { WHITE } else { black }, &name);
        let vy = ry.max(iy);
        let vh = (ry + rh).min(iy + ih) - vy;
        if vh > 0 {
            u.hit(W::Row(0, r), (ix, vy, inner, vh), true);
        }
    }
    u.c.set_clip(None);
    // CD Names (ToolCheckboxWindow at 280, 52).
    let cb = W::Header(0);
    // ToolCheckboxWindow's toggleOn / toggleOff (Extension.CheckboxOn / Off).
    let tdef = u.assets.classes.defaults("ToolCheckboxWindow");
    let tpath = match find(&tdef, if v.cd { "toggleOn" } else { "toggleOff" }) {
        Some(Value::Path(p)) => p.clone(),
        _ => String::new(),
    };
    if let Some(t) = u.hud.tex(u.assets, &tpath) {
        u.c.texture(ox + 280, oy + 52, t.w as i32, t.h as i32, 0, 0, &t, Style::Masked, WHITE);
    }
    let cd = crate::inventory_screen::label(&v.lay.cd_caption);
    u.c.text(&sans, ox + 296, oy + 52, 70, 13, HAlign::Left, VAlign::Center, black, &cd);
    u.hit(cb, (ox + 280, oy + 52, 86, 13), true);
    // What's playing.
    if let Some((name, musician)) = v.now.clone() {
        let np = v.lay.now_playing.clone();
        u.c.text(&title_font, ox + 280, oy + 75, 85, 16, HAlign::Left, VAlign::Top, black, &np);
        u.wrapped(&small, ox + 280, oy + 95, 85, 40, HAlign::Left, VAlign::Top, black, &name);
        u.wrapped(&small, ox + 280, oy + 135, 85, 30, HAlign::Center, VAlign::Center, black, &musician);
        let p = crate::jukebox::elapsed(juke_pos(v, now));
        u.c.text(&title_font, ox + 280, oy + 170, 85, 16, HAlign::Center, VAlign::Top, black, &p);
    }
    // The buttons (EnableButtons: all but Close want a row).
    let any = v.sel.is_some();
    for (k, b) in v.lay.buttons.clone().iter().enumerate() {
        let w = W::MenuBtn(k as u8);
        let enabled = any || b.var == "btnClose";
        let small_b = b.w < 75;
        let set = if !enabled {
            "Normal"
        } else if u.pressed == Some(w) && u.hover == Some(w) {
            "Pressed"
        } else {
            "Normal"
        };
        let name = if small_b { format!("SmallToolButtonWindow_{set}") } else { format!("ToolButtonWindow_{set}") };
        // The small buttons' art is the mod's (an import of tnmPlayMusicWindow's package).
        match u.assets.classes.resolve_ref("tnmPlayMusicWindow", &name, "Texture").and_then(|p| u.hud.tex(u.assets, &p)) {
            Some(t) => u.c.texture(ox + b.x, oy + b.y, b.w, b.h, 0, 0, &t, Style::Normal, WHITE),
            None => u.draw(&name, ox + b.x, oy + b.y, b.w, b.h, Style::Normal, WHITE),
        }
        let cap = crate::inventory_screen::label(&b.caption);
        let shift = if set == "Pressed" { 1 } else { 0 };
        if enabled {
            u.c.text(&sans, ox + b.x + shift, oy + b.y + shift, b.w, b.h, HAlign::Center, VAlign::Center, black, &cap);
        } else {
            u.c.text(&sans, ox + b.x + 1, oy + b.y + 1, b.w, b.h, HAlign::Center, VAlign::Center, WHITE, &cap);
            u.c.text(&sans, ox + b.x, oy + b.y, b.w, b.h, HAlign::Center, VAlign::Center, [128, 128, 128], &cap);
        }
        u.hit(w, (ox + b.x, oy + b.y, b.w, b.h), enabled);
    }
    // tnmJukeboxWindow: how many are unlocked.
    if v.unlocked_only && !v.lay.unlocked.is_empty() {
        let t = v.lay.unlocked.replacen("%s", &format!("{}/{}", v.rows.len(), crate::jukebox::slots()), 1);
        u.wrapped(&small, ox + 17, oy + 413, 255, 14, HAlign::Center, VAlign::Top, black, &t);
    }
}

/// The music player's clock (real seconds since the first call).
pub(super) fn juke_now() -> f64 {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    START.get_or_init(std::time::Instant::now).elapsed().as_secs_f64()
}

/// The music player: open one asked for (the Jukebox accessory, the PlayMusicWindow cheat); once its window is
/// gone however it closed (Escape too), the map's music comes back (DestroyWindow).
pub(super) fn juke_tick(st: &mut Menus, assets: &mut RuntimeAssets) {
    static UP: AtomicBool = AtomicBool::new(false);
    if let Some(unlocked_only) = crate::jukebox::take_open() {
        let f = Frame { class: "tnmJukeboxWindow".into(), cw: JUKE_W, ch: JUKE_H, ..default() };
        // tnmPlayMusicWindow.InitWindow: the music manager goes quiet ("Blank.ogg") while it's up.
        crate::sound::juke(crate::sound::JukeReq::Stop);
        st.stack.push(Win { f, body: Body::Juke(Box::new(juke_view(assets, unlocked_only))), pos: None, focus: None, hides_below: true, drop: None });
        UP.store(true, Ordering::Relaxed);
    }
    let up = st.stack.iter().any(|w| matches!(w.body, Body::Juke(_)));
    if !up && UP.swap(false, Ordering::Relaxed) {
        crate::sound::juke(crate::sound::JukeReq::Release);
    }
}
