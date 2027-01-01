//! What the HUD shows, gathered once a frame.

use super::*;

/// The weapon in hand, as the ammo display and belt see it.
#[derive(Clone, Default)]
pub struct HeldView {
    pub(super) class: String,
    pub(super) ammo_class: Option<String>,
    pub(super) reload_count: u32,
    /// Rounds in the gun (Clips).
    pub(super) loaded: i32,
    pub(super) reloading: bool,
    pub(super) can_track: bool,
    /// A pickup in hand (medkit, tool), not a weapon: no ammo display.
    pub(super) item: bool,
}

/// What the HUD shows this frame, gathered from the game state.
#[derive(Default)]
pub struct Snapshot {
    pub(super) parts: [i32; 6],
    pub(super) energy: f32,
    pub(super) breath: Option<f32>,
    /// Sprint stamina 0..1 (stamina.rs), when Sprint is on and not under water.
    pub(super) stamina: Option<f32>,
    pub(super) swim_time: f32,
    /// Unreal yaw units.
    pub(super) yaw: i32,
    /// The eye, in Unreal units (Sound Captions' sides).
    pub(super) at: glam::DVec3,
    pub(super) dead: bool,
    pub(super) held: Option<HeldView>,
    pub(super) pending: Option<usize>,
    pub(super) loaded_ammo: HashMap<String, String>,
    pub(super) lock_text: String,
    pub(super) lock_color: Rgb,
    /// Installed toggleable augs by hotkey: (hotkey, small icon, active).
    pub(super) augs: Vec<(i32, String, bool)>,
    /// How the player stands, in a word (an overhaul's option).
    pub(super) stance: &'static str,
    /// Weapons with mods on them, under an overhaul.
    pub(super) mods: HashMap<String, crate::weapons::ModState>,
    /// Running charged pickups: (class, charge fraction).
    pub(super) items: Vec<(String, f32)>,
}

/// This frame's inputs to the windows' layout and drawing (DeusExHUD.ConfigurationChanged): screen size, what the
/// conversation / cut-scene state hides or moves, and the text, fonts and sizes of the text windows.
pub(super) struct HudFrame {
    pub(super) s: i32,
    pub(super) sw: i32,
    pub(super) sh: i32,
    pub(super) hit_h: i32,
    pub(super) compass_h: i32,
    pub(super) con: crate::conui::ConView,
    pub(super) third: bool,
    pub(super) menu: bool,
    pub(super) first_w: i32,
    pub(super) first_h: i32,
    pub(super) up_h: i32,
    pub(super) low_h: i32,
    pub(super) bark_w: i32,
    pub(super) bark_h: i32,
    pub(super) win_pos: f32,
    pub(super) rec_head: Option<Arc<UiFont>>,
    pub(super) rec_small: Option<Arc<UiFont>>,
    pub(super) rec_any: bool,
    pub(super) rec_w: i32,
    pub(super) rec_h: i32,
    pub(super) start_font: Option<Arc<UiFont>>,
    pub(super) start: Option<(String, f32, f32)>,
    pub(super) start_lines: Vec<String>,
    pub(super) start_w: i32,
    pub(super) start_h: i32,
    /// The information window's text id (crate::info::shown), when one is up.
    pub(super) info_id: Option<u64>,
    pub(super) info_font: Option<Arc<UiFont>>,
    pub(super) info_lines: Vec<(u8, [u8; 3], Vec<String>)>,
    pub(super) info_w: i32,
    pub(super) info_h: i32,
    pub(super) stay_msg: Option<String>,
    pub(super) msg_font: Option<Arc<UiFont>>,
    pub(super) fps_text: Option<String>,
    pub(super) fps_w: i32,
    pub(super) fps_h: i32,
    pub(super) debug_lines: Vec<String>,
    pub(super) debug_w: i32,
    pub(super) debug_h: i32,
    pub(super) net_lines: Vec<(String, [u8; 3])>,
    /// Sound Captions (access.rs).
    pub(super) cap_lines: Vec<(String, [u8; 3])>,
    pub(super) net_w: i32,
    /// Goals and pinned notes: a line, and whether it starts one.
    pub(super) goal_lines: Vec<(String, bool)>,
    pub(super) goal_w: i32,
    pub(super) goal_h: i32,
    pub(super) cap_w: i32,
    pub(super) cap_h: i32,
    pub(super) net_h: i32,
    pub(super) msg_w: i32,
    pub(super) msg_h: i32,
    pub(super) ammo_visible: bool,
    pub(super) log_font: Option<Arc<UiFont>>,
    pub(super) log_w: i32,
    pub(super) log_lines: Vec<String>,
    pub(super) log_h: i32,
    pub(super) log_visible: bool,
    pub(super) damage_visible: bool,
    pub(super) face_split: bool,
}

/// The goals still open and the notes pinned, as the overhaul's options have them on the screen.
fn goals_in_sight(f: &UiFont, width: i32) -> Vec<(String, bool)> {
    let (goals, pins) = (their!("bShowGoalsOnScreen"), their!("bShowPinnedNotesOnScreen"));
    if !goals && !pins {
        return Vec::new();
    }
    let g = crate::consys::lock();
    let Some(st) = g.as_ref() else { return Vec::new() };
    let mut out: Vec<(String, bool)> = Vec::new();
    let mut put = |text: &str| out.extend(crate::uicanvas::wrap(f, text, width).into_iter().enumerate().map(|(i, l)| (l, i == 0)));
    for primary in [true, false] {
        for x in st.goals.iter().filter(|x| goals && !x.completed && x.primary == primary) {
            put(&format!("- {}", x.text));
        }
    }
    for n in st.pinned.iter().filter(|_| pins) {
        put(&format!("* {n}"));
    }
    out.truncate(24);
    out
}

/// How he stands, as far as it is to be shown (1: only walking or running; 2: only what isn't usual).
fn stance(p: &crate::Player) -> &'static str {
    let how = setting!("their:iStanceHud") as i32;
    if how == 0 {
        return "";
    }
    let walks = crate::player::walking();
    let pace = if walks { "Walking" } else { "Running" };
    let special = if p.swimming {
        "Swimming"
    } else if p.lean.abs() > 1.0 {
        "Leaning"
    } else if crate::mantle::active() {
        "Climbing"
    } else if p.crouched {
        "Crouching"
    } else {
        ""
    };
    match (special, how) {
        ("", 2) if walks != crate::settings::always_run() => "",
        ("", _) => pace,
        (_, 1) => "",
        (s, _) => s,
    }
}

/// The snapshot the windows draw from: health, energy, breath, the weapon in hand, the lock line, augs and charged
/// items.
#[allow(clippy::too_many_arguments)]
pub(super) fn gather_snapshot(
    snap: &mut Snapshot,
    ph: &PlayerHealth,
    weapons: &Weapons,
    clips: &Clips,
    lock_text: &Text,
    lock_color: &TextColor,
    charged: &crate::charged::ActiveCharged,
    player: &crate::Player,
    yaw: i32,
    swim_time: f32,
) {
    let p = &ph.parts;
    // The snapshot the windows draw from: kept between frames and updated in place (strings and lists copied only
    // when they changed, so a steady HUD allocates nothing).
    snap.parts = [P_HEAD, P_TORSO, P_ARM_L, P_ARM_R, P_LEG_L, P_LEG_R].map(|i| p[i].max(0.0).round() as i32);
    snap.energy = ph.energy;
    snap.breath = ph.breath;
    snap.stamina = if ph.breath.is_some() { None } else { crate::stamina::fraction() };
    snap.swim_time = swim_time;
    snap.yaw = yaw;
    snap.dead = ph.dead;
    match weapons.held.as_ref() {
        Some(h) => {
            let v = snap.held.get_or_insert_with(HeldView::default);
            if v.class != h.stats.class {
                v.class.clone_from(&h.stats.class);
            }
            if v.ammo_class != h.stats.ammo_class {
                v.ammo_class.clone_from(&h.stats.ammo_class);
            }
            v.reload_count = h.stats.reload_count;
            v.loaded = *clips.0.get(&h.stats.class).unwrap_or(&0) as i32;
            v.reloading = h.state == WState::Reloading;
            v.can_track = h.stats.can_track;
            v.item = h.stats.item || h.stats.class == "POVCorpse";
        }
        None => snap.held = None,
    }
    snap.pending = weapons.pending;
    snap.stance = stance(player);
    if crate::overhaul::active() && snap.mods != weapons.mods {
        snap.mods.clone_from(&weapons.mods);
    }
    if snap.loaded_ammo != weapons.loaded_ammo {
        snap.loaded_ammo.clone_from(&weapons.loaded_ammo);
    }
    if snap.lock_text != lock_text.0 {
        snap.lock_text.clone_from(&lock_text.0);
    }
    snap.lock_color = {
        let c = lock_color.0.to_srgba();
        [(c.red * 255.0) as u8, (c.green * 255.0) as u8, (c.blue * 255.0) as u8]
    };
    // bHUDShowAllAugs: every installed aug that can be toggled, lit while on (by hotkey).
    {
        let g = crate::abilities::lock();
        let mut n = 0;
        if let Some(a) = g.as_ref() {
            // (Augmentation Display "Active Only": just the running ones, as AddAugmentationDisplay adds them.)
            let all = crate::settings::hud_show_all_augs();
            for x in a.augs.list.iter().filter(|x| x.has && !x.def.always_active && (all || x.active)) {
                if n == snap.augs.len() {
                    snap.augs.push((0, String::new(), false));
                }
                let e = &mut snap.augs[n];
                e.0 = x.hotkey;
                if e.1 != x.def.small_icon {
                    e.1.clone_from(&x.def.small_icon);
                }
                e.2 = x.active;
                n += 1;
            }
        }
        snap.augs.truncate(n);
        snap.augs.sort_by_key(|x| x.0);
    }
    snap.items.truncate(charged.0.len());
    for (k, c) in charged.0.iter().enumerate() {
        let f = (c.charge / c.max.max(1.0)).clamp(0.0, 1.0);
        match snap.items.get_mut(k) {
            Some(e) => {
                if e.0 != c.class {
                    e.0.clone_from(&c.class);
                }
                e.1 = f;
            }
            None => snap.items.push((c.class.clone(), f)),
        }
    }
}

/// HUDLogDisplay / DamageHUDDisplay / HUDReceivedDisplay inputs: new messages to the log, damage icons, received
/// items, and their timers.
pub(super) fn take_messages(
    hud: &mut ClassicHud,
    assets: &mut RuntimeAssets,
    msg: &mut crate::movers::HudMessage,
    ph: &mut PlayerHealth,
    dt: f32,
) {
    // Player messages (ClientMessage) go to the message log; the death prompt and keypad entry line stay where
    // they are. A message is new when its text changes or its timer is set again.
    if (msg.text != hud.seen_msg.0 || msg.time_left > hud.seen_msg.1 + 0.01)
        && !msg.text.is_empty() && msg.time_left > 1.0 && msg.time_left <= 100.0 {
            let t = msg.text.clone();
            hud.add_log(&t);
            msg.time_left = 0.0;
        }
    if hud.seen_msg.0 != msg.text {
        hud.seen_msg.0.clone_from(&msg.text);
    }
    hud.seen_msg.1 = msg.time_left;
    for m in MESSAGES
        .lock()
        .map(|mut q| std::mem::take(&mut *q))
        .unwrap_or_default()
    {
        hud.add_log(&m);
    }
    hud.take_clear();
    hud.since_log += dt;
    hud.log.iter_mut().for_each(|l| l.1 += dt);
    hud.log.retain(|l| l.1 <= log_timeout());
    for (t, off) in std::mem::take(&mut ph.damage_icons) {
        hud.add_damage(&t, off);
    }
    if let Some(a) = ph.absorb.take() {
        hud.absorb = a;
    }
    for d in hud.damage.iter_mut().filter(|d| d.active) {
        d.age += dt;
    }
    if CLEAR_RECEIVED.swap(false, std::sync::atomic::Ordering::Relaxed) {
        hud.received.clear();
    }
    for class in RECEIVED
        .lock()
        .map(|mut r| std::mem::take(&mut *r))
        .unwrap_or_default()
    {
        let icon = hud.path_default(assets, &class, "Icon");
        let label = hud
            .str_default(assets, &class, "beltDescription")
            .unwrap_or_default();
        hud.received.push((icon, label));
        hud.received_t = 0.0;
    }
    hud.received_t += dt;
    if hud.received_t > RECEIVED_TIME {
        hud.received.clear();
    }
}

/// DeusExHUD.ConfigurationChanged: what hides or moves the windows this frame and the text windows' contents and
/// sizes (the mission start text types on here).
#[allow(clippy::too_many_arguments)]
pub(super) fn hud_frame(
    hud: &mut ClassicHud,
    assets: &mut RuntimeAssets,
    msg: &crate::movers::HudMessage,
    snap: &Snapshot,
    s: i32,
    sw: i32,
    sh: i32,
    dt: f32,
) -> HudFrame {
    let rec_head = hud.font(assets, "FontMenuHeaders_DS");
    let rec_small = hud.font(assets, "FontMenuSmall_DS");
    let rec_any = !hud.received.is_empty();
    let (rec_w, rec_h) = match (&rec_head, &rec_small) {
        (Some(h), Some(sm)) => received_size(h, sm, &hud.received),
        _ => (0, 0),
    };

    // DeusExHUD.ConfigurationChanged.
    let hit_h = Win::Hit.size().1;
    let compass_h = Win::Compass.size().1;
    // Persona screens and third-person conversations hide the HUD.
    let con = crate::conui::view();
    // (A cut scene is the same: Paralyzed with the letterbox, HUD hidden.)
    let third = con.play.as_ref().is_some_and(|p| !p.first_person) || crate::cinematic::letterbox();
    let menu = crate::inventory_screen::screen_open() || third || crate::cinematic::transit();
    let first_w = (sw - 100).min(800);
    let first_h = match &con.play {
        Some(p) if p.first_person => crate::conui::first_height(hud, assets, p, first_w),
        _ => 0,
    };
    let cine = crate::cinematic::letterbox() || con.play.as_ref().is_some_and(|p| p.forced);
    let (up_h, low_h) = if cine {
        let b = crate::conui::cinematic_letterbox(sw, sh);
        (b, b)
    } else {
        crate::conui::letterbox(sh)
    };
    // HUDBarkDisplay: where the first-person conversation window goes, above it while that's up.
    let bark_w = (sw - 100).min(800);
    let bark_h = if con.barks.is_empty() {
        0
    } else {
        crate::conui::bark_height(hud, assets, &con.barks, bark_w)
    };
    let win_pos = if crate::cinematic::letterbox() { 1.0 } else { con.play.as_ref().map_or(0.0, |p| p.win_pos) };
    let (start_font, start, start_lines, start_w, start_h) = start_text_window(hud, assets, dt);
    let (info_id, info_font, info_lines, info_w, info_h) = info_window(hud, assets, sw, sh);
    // A message that stays up: the death prompt.
    let stay_msg = (msg.time_left > 100.0 && !msg.text.is_empty()).then(|| msg.text.clone());
    let msg_font = hud.font(assets, "FontMenuSmall_DS");
    let fps_text = crate::fps::text().filter(|t| !t.is_empty());
    let (fps_w, fps_h) = match (&fps_text, &msg_font) {
        (Some(t), Some(f)) => (f.width(t) + 2, f.height + 2),
        _ => (1, 1),
    };
    let debug_text = DEBUG_TEXT.lock().ok().and_then(|g| g.clone());
    let debug_lines: Vec<String> = match (&debug_text, &msg_font) {
        (Some(t), Some(f)) => debug_lines(f, t, sw - 16),
        _ => Vec::new(),
    };
    let (debug_w, debug_h) = match &msg_font {
        Some(f) if !debug_lines.is_empty() => (
            debug_lines.iter().map(|l| f.width(l)).max().unwrap_or(1) + 2,
            debug_lines.len() as i32 * f.height + 2,
        ),
        _ => (1, 1),
    };
    let net_lines = crate::netplay::hud_lines();
    let (net_w, net_h) = match &msg_font {
        Some(f) if !net_lines.is_empty() => (
            net_lines.iter().map(|(l, _)| f.width(l)).max().unwrap_or(1).min(sw - 40) + 4,
            net_lines.len() as i32 * (f.height + 1) + 2,
        ),
        _ => (1, 1),
    };
    let cap_font = hud.font(assets, crate::access::subtitle_font("FontMenuSmall_DS"));
    let cap_lines = if snap.dead { Vec::new() } else { crate::access::captions(dt, snap.at, snap.yaw as f64 / 65536.0 * std::f64::consts::TAU) };
    let (cap_w, cap_h) = match &cap_font {
        Some(f) if !cap_lines.is_empty() => (cap_lines.iter().map(|(l, _)| f.width(l)).max().unwrap_or(1) + 16, cap_lines.len() as i32 * (f.height + 1) + 8),
        _ => (1, 1),
    };
    let goal_font = hud.font(assets, crate::access::reading_font("FontMenuSmall_DS"));
    let goal_lines = goal_font.as_ref().map(|f| goals_in_sight(f, (sw / 4).clamp(120, 220))).unwrap_or_default();
    let (goal_w, goal_h) = match &goal_font {
        Some(f) if !goal_lines.is_empty() => (goal_lines.iter().map(|(l, _)| f.width(l)).max().unwrap_or(1) + 12, goal_lines.len() as i32 * f.height + 8),
        _ => (1, 1),
    };
    let (msg_w, msg_h) = match (&stay_msg, &msg_font) {
        (Some(t), Some(f)) => (f.width(t) + 2, f.height + 2),
        _ => (1, 1),
    };
    let ammo_visible = snap.held.as_ref().is_some_and(|h| !h.item) && !snap.dead && !menu;
    let log_font = hud.font(assets, crate::access::reading_font("FontMenuSmall_DS"));
    // msgLog: right of the hit display, as wide as the screen allows (no active items column yet).
    let log_w = sw - Win::Hit.size().0 - 40;
    let log_lines = log_font
        .as_ref()
        .map(|f| wrap_log(f, &hud.log, log_w - (32 + LOG_MARGIN * 3) - LOG_MARGIN))
        .unwrap_or_default();
    let line_h = log_font.as_ref().map_or(11, |f| f.height);
    let log_h =
        (LOG_TOP + line_h * log_lines.len().max(LOG_LINES) as i32 + LOG_MARGIN).max(LOG_MIN_HEIGHT);
    // (An overhaul may keep the log away while somebody is on the infolink.)
    let hushed = crate::overhaul::active() && setting!("their:bShowSmallLog") < 0.5 && con.link.is_some();
    let log_visible = !hud.log.is_empty() && hud.since_log <= log_timeout() && !snap.dead && !hushed;
    let damage_visible = hud.damage.iter().any(|d| d.active) && !snap.dead;
    // Lean Updates: the InfoLink's portrait and its interference on a window of their own (Win::InfoLinkFace), laid
    // over the InfoLink, so the rest of it is redrawn when its text changes instead of every frame. Only with a
    // portrait to draw: it's opaque, so the face window covers that spot of the InfoLink exactly (conui.rs's tests
    // check the two add up).
    let face_split = crate::perf::lean_updates()
        && con
            .link
            .as_ref()
            .is_some_and(|l| l.show_portrait && l.portrait.as_ref().is_some_and(|p| hud.tex(assets, p).is_some()));
    HudFrame {
        s,
        sw,
        sh,
        hit_h,
        compass_h,
        con,
        third,
        menu,
        first_w,
        first_h,
        up_h,
        low_h,
        bark_w,
        bark_h,
        win_pos,
        rec_head,
        rec_small,
        rec_any,
        rec_w,
        rec_h,
        start_font,
        start,
        start_lines,
        start_w,
        start_h,
        info_id,
        info_font,
        info_lines,
        info_w,
        info_h,
        stay_msg,
        msg_font,
        fps_text,
        fps_w,
        fps_h,
        debug_lines,
        debug_w,
        debug_h,
        net_lines,
        cap_lines,
        net_w, cap_w, cap_h, goal_lines, goal_w, goal_h,
        net_h,
        msg_w,
        msg_h,
        ammo_visible,
        log_font,
        log_w,
        log_lines,
        log_h,
        log_visible,
        damage_visible,
        face_split,
    }
}
