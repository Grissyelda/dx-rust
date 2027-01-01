//! Aiming: DeusExWeapon.CalculateAccuracy for the player (skill, standing-still bonus) and the HUD crosshair
//! with the accuracy brackets from AugmentationDisplayWindow (red on enemies, green on friends).

use crate::actors::{Blockers, World};
use crate::ai::Npc;
use crate::movers::Movers;
use crate::weapons::{RuntimeAssets, WState, Weapons};
use crate::{FlyCam, LevelRes, Player, SkyCam};
use bevy::{
    asset::RenderAssetUsages,
    image::{ImageSampler, ImageSamplerDescriptor},
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
};
use dx_level::bevy_to_ue;
use glam::DVec3;
use imsim_core::movement::CollisionWorld;
use unreal_pkg::props::find;

/// The player's current aim.
#[derive(Resource, Default)]
pub struct Aim {
    /// Seconds spent standing still (DeusExWeapon.standingTimer).
    pub standing: f32,
    /// 0 = dead on, 1 = way off (DeusExWeapon.currentAccuracy).
    pub accuracy: f32,
    /// currentAccuracy before the scope adjustment: how much a zoomed scope wanders.
    pub sway: f32,
    held_class: Option<String>,
}

#[derive(Component)]
pub struct CrossImage;
/// Crosshair texture size in UI units.
#[derive(Component)]
pub struct CrossSize(f32, f32);

/// Deus Ex UI scale for this window, in physical pixels per UI unit (the nearest whole multiple of 600 lines).
pub fn ui_scale(win: &Window) -> f32 {
    // DeusExRootWindow: whole multiples of 600 lines; the HUD Scale setting goes one step either way.
    let base = (win.physical_height() as f32 / 600.0).round();
    let step = crate::settings::hud_scale_step() as f32;
    // (Large only while the belt still fits across: 4:3 windows are too narrow for it.)
    let step = if step > 0.0 && win.physical_width() as f32 / (base + step) < 600.0 { 0.0 } else { step };
    (base + step).max(1.0)
}
/// Scale for a full-screen window of w x h UI units (inventory, computers, menus): Medium is the largest whole
/// multiple that fits the window (as before); the HUD Scale setting steps it the same way as the HUD, though never
/// past what fits.
/// The inventory, computer and menu screens' scale: (the whole-number scale their canvas is drawn at, the scale
/// shown on screen). HUD Scale Small = one whole step down, Medium = the largest whole fit (crisp pixels, as
/// before), Large = as big as fits (fractional: the canvas is drawn at the next whole scale up and filtered down,
/// so a 640 x 480 screen fills a Steam Deck's 800 lines instead of sitting at 1x).
pub fn screen_scales(win: &Window, w: i32, h: i32) -> (i32, f32) {
    let (pw, ph) = (win.physical_width() as f32, win.physical_height() as f32);
    let fitf = (pw / w as f32).min(ph / h as f32).max(1.0);
    let fit = fitf.floor() as i32;
    // HD Interface: drawn at the resolution it's shown at (up to 3x: a 4K screen's 4x is filtered up from that).
    if crate::uicanvas::hd_on() {
        let k = match crate::settings::hud_scale_step() {
            s if s > 0 => fitf,
            s => (fit + s).clamp(1, fit) as f32,
        };
        return ((k.ceil() as i32).clamp(1, 3), k);
    }
    match crate::settings::hud_scale_step() {
        s if s > 0 => (fitf.ceil() as i32, fitf),
        s => {
            // Whole-number scales: drawn at 1x and enlarged by the GPU (nearest), the same picture as drawing every
            // pixel k x k on the CPU - which cost k^2 times the drawing, conversion, comparison and upload every
            // frame (the inventory screen's dropped frames at 1080p and up).
            let k = (fit + s).clamp(1, fit);
            (1, k as f32)
        }
    }
}

/// Settings > Enhancements > Interface: HD Interface.
pub fn hd_system() {
    crate::uicanvas::set_hd(setting!("HDInterface") > 0.5);
}

/// Linear filtering for a screen canvas shown at a fractional scale (nearest when whole).
pub fn set_filter(images: &mut Assets<Image>, img: &Handle<Image>, render: i32, display: f32) {
    use bevy::image::ImageSampler;
    // Nearest when the picture is shown at a whole multiple of the size it was drawn at.
    let ratio = display / render.max(1) as f32;
    let linear = (ratio - ratio.round()).abs() > 1e-3;
    static LAST: std::sync::Mutex<Vec<(bevy::asset::AssetId<Image>, bool)>> = std::sync::Mutex::new(Vec::new());
    let Ok(mut last) = LAST.lock() else { return };
    let id = img.id();
    if last.iter().any(|(i, l)| *i == id && *l == linear) {
        return;
    }
    if let Some(mut im) = images.get_mut(id) {
        im.sampler = if linear { ImageSampler::linear() } else { ImageSampler::nearest() };
        last.retain(|(i, _)| *i != id);
        last.push((id, linear));
    }
}

#[derive(Component)]
pub struct Bracket {
    index: usize,
    shadow: bool,
}

/// Bracket corner length in pixels (AugmentationDisplayWindow.corner).
const CORNER: f32 = 9.0;

/// Standing time shots took back (ms), applied by aim_system.
static BLOOM: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// The Nameless Mod: a shot takes `secs` off the standing timer.
pub fn shot_bloom(secs: f32) {
    BLOOM.fetch_add((secs * 1000.0) as u32, std::sync::atomic::Ordering::Relaxed);
}

/// Update the standing timer and accuracy every frame, like DeusExWeapon.Tick.
pub fn aim_system(
    time: Res<Time>,
    player: Res<Player>,
    weapons: Res<Weapons>,
    mut aim: ResMut<Aim>,
    ph: Res<crate::ai::PlayerHealth>,
    zoom: Res<crate::weapons::Zoom>,
) {
    let _prof = crate::prof::scope("hud::aim_system");
    let dt = time.delta_secs();
    let Some(h) = weapons.held.as_ref() else {
        aim.held_class = None;
        aim.standing = 0.0;
        return;
    };
    // BringUp resets the standing bonus (Sidearm perk: not when a pistol comes up).
    let skill_of = |s: &str| h.stats.governing_skill.as_deref().is_some_and(|g| g.eq_ignore_ascii_case(s));
    let keep = skill_of("SkillWeaponPistol") && crate::perks::has("PerkSidearm");
    if aim.held_class.as_deref() != Some(h.stats.class.as_str()) || (h.state == WState::Selecting && !keep) {
        aim.held_class = Some(h.stats.class.clone());
        if !keep {
            aim.standing = 0.0;
        }
    }
    let speed = player.body.velocity.length() as f32;
    if speed < 10.0 {
        // Steady perk: the rifle's standing-still bonus builds faster.
        let mult = match crate::perks::value_if("PerkSteady") {
            Some(v) if skill_of("SkillWeaponRifle") => 1.0 + v,
            _ => 1.0,
        };
        if crate::tnmmode::active() {
            // TNMWeapon.Tick: 1.2 x real time up to 8 s, and not while reloading.
            if aim.standing < crate::tnmweapon::STAND_CAP && h.state != WState::Reloading {
                aim.standing += crate::tnmweapon::STAND_GROW * dt;
            }
        } else {
            aim.standing += dt * mult;
        }
    } else if crate::tnmmode::active() {
        aim.standing = (aim.standing - crate::tnmweapon::STAND_MOVE * dt * speed).max(0.0);
    } else {
        aim.standing = (aim.standing - 0.03 * dt * speed).max(0.0);
    }
    // TNMWeapon.Fire: shots since last frame took standing time back.
    let bloom = BLOOM.swap(0, std::sync::atomic::Ordering::Relaxed) as f32 / 1000.0;
    if bloom > 0.0 {
        aim.standing = (aim.standing - bloom).max(0.0);
    }
    let skill = h.stats.skill;
    // Wounded arms and head make aiming worse.
    let ambidextrous = skill_of("SkillWeaponPistol") && crate::perks::has("PerkAmbidextrous");
    // uc: DeusExWeapon.CalculateAccuracy
    // Spec (our words): weapon BaseAccuracy + the skill's value (lower is better) + wound penalties, then standing
    // still takes off standingTimer / (15 + 29 x skill), at most 0.6, never below 0.1 if it started above it.
    let mut acc = h.stats.base_accuracy + skill + ph.accuracy_penalty_with(ambidextrous);
    acc += crate::tnmweapon::accuracy_add(&h.stats.class, zoom.0.is_some() || h.lasing);
    let before = acc;
    if aim.standing > 0.0 {
        let div = (15.0 + 29.0 * skill).max(0.0);
        acc -= if div > 0.0 {
            (aim.standing / div).clamp(0.0, 0.6)
        } else {
            0.6
        };
        if acc < 0.1 && before > 0.1 {
            acc = 0.1;
        }
    }
    let own = crate::scripts::arms::now(&h.stats.class);
    if let Some(n) = &own {
        acc = n.accuracy;
    }
    aim.sway = acc.max(0.0);
    // TraceFire: with the laser on the shot is dead on.
    if h.lasing {
        aim.accuracy = 0.0;
        return;
    }
    // TraceFire: an unused scope costs 0.2.
    // (The Nameless Mod's TraceFire has no such cost.)
    if h.stats.has_scope && zoom.0.is_none() {
        if !crate::tnmmode::active() && own.is_none() {
            acc += 0.2;
        }
    } else if h.stats.has_scope {
        // Zoomed in: the shot goes where the (swaying) scope points.
        acc = 0.0;
    }
    aim.accuracy = crate::aimmode::accuracy(acc.max(0.0));
}

/// Seconds since start at which the player last did some damage.
static HIT_AT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
const HIT_SECS: f32 = 0.25;

/// One of his blows told (an overhaul's hit markers).
pub fn hit_told(now: f32) {
    HIT_AT.store(now.max(0.01).to_bits(), std::sync::atomic::Ordering::Relaxed);
}

/// The marker over the crosshair.
#[derive(Component)]
pub struct HitMark;

/// Four short strokes pointing at the middle.
fn hit_mark() -> Vec<u8> {
    const N: i32 = 15;
    let mut px = vec![0; (N * N * 4) as usize];
    for y in 0..N {
        for x in 0..N {
            let (dx, dy) = ((x - N / 2).abs(), (y - N / 2).abs());
            if (3..=6).contains(&dx) && dx == dy {
                let i = ((y * N + x) * 4) as usize;
                px[i..i + 4].copy_from_slice(&[255; 4]);
            }
        }
    }
    px
}

pub fn hit_mark_system(time: Res<Time>, windows: Query<&Window>, mut mark: Query<(&mut ImageNode, &mut Node, &mut Visibility), With<HitMark>>) {
    let Some(win) = windows.iter().next() else { return };
    let at = f32::from_bits(HIT_AT.load(std::sync::atomic::Ordering::Relaxed));
    let left = 1.0 - (time.elapsed_secs() - at) / HIT_SECS;
    let show = at > 0.0 && (0.0..=1.0).contains(&left) && setting!("their:bHitmarkerOn") > 0.5;
    for (mut img, mut node, mut vis) in &mut mark {
        vis.set_if_neq(if show { Visibility::Inherited } else { Visibility::Hidden });
        if show {
            let px = ui_scale(win) / win.scale_factor();
            let size = 15.0 * px;
            crate::uinode::set_rect(&mut node, (win.width() - size) * 0.5, (win.height() - size) * 0.5, size, size);
            img.color = Color::WHITE.with_alpha(left);
        }
    }
}

pub fn spawn_crosshair(
    commands: &mut Commands,
    assets: &mut RuntimeAssets,
    images: &mut Assets<Image>,
) {
    let tex = assets
        .lib
        .load_image_masked("DeusExUI.UserInterface.CrossSquare")
        .map(|t| {
            let mut img = Image::new(
                Extent3d {
                    width: t.width,
                    height: t.height,
                    depth_or_array_layers: 1,
                },
                TextureDimension::D2,
                t.mips[0].clone(),
                TextureFormat::Rgba8UnormSrgb,
                RenderAssetUsages::RENDER_WORLD,
            );
            img.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor::nearest());
            (images.add(img), t.width as f32, t.height as f32)
        });
    let mark = ui_image(images, 15, 15, hit_mark());
    commands.spawn((ImageNode::new(mark), Node { position_type: PositionType::Absolute, ..default() }, Visibility::Hidden, HitMark));
    if let Some((h, w, ht)) = tex {
        commands.spawn((
            ImageNode::new(h),
            Node {
                position_type: PositionType::Absolute,
                width: Val::Px(w),
                height: Val::Px(ht),
                ..default()
            },
            CrossImage,
            CrossSize(w, ht),
        ));
    }
    for shadow in [true, false] {
        for index in 0..8 {
            commands.spawn((
                Node {
                    position_type: PositionType::Absolute,
                    ..default()
                },
                BackgroundColor(if shadow { Color::BLACK } else { Color::WHITE }),
                Visibility::Hidden,
                Bracket { index, shadow },
            ));
        }
    }
}

/// Place the crosshair and the accuracy brackets; color them by what is under the crosshair.
#[allow(clippy::too_many_arguments)]
pub fn crosshair_system(
    windows: Query<&Window>,
    cam: Single<&Transform, (With<FlyCam>, Without<SkyCam>)>,
    level: Res<LevelRes>,
    blockers: Res<Blockers>,
    mv: Res<Movers>,
    weapons: Res<Weapons>,
    aim: Res<Aim>,
    npcs: Query<&Npc>,
    mut cross: Query<
        (&mut ImageNode, &mut Node, &CrossSize, &mut Visibility),
        (With<CrossImage>, Without<Bracket>),
    >,
    mut brackets: Query<
        (&Bracket, &mut Node, &mut BackgroundColor, &mut Visibility),
        Without<CrossImage>,
    >,
    zoom: Res<crate::weapons::Zoom>,
    ph: Res<crate::ai::PlayerHealth>,
) {
    let _prof = crate::prof::scope("hud::crosshair_system");
    let Some(win) = windows.iter().next() else {
        return;
    };
    // Deus Ex draws its UI in scaled units: an integer scale for the screen (2x at 1080p).
    let s = ui_scale(win);
    let px = s / win.scale_factor();
    let (w, h) = (
        win.physical_width() as f32 / s,
        win.physical_height() as f32 / s,
    );
    // Modern Aiming: the crosshair and brackets sit on the drifting point of aim (aimmode.rs).
    let (sx, sy) = {
        let s = crate::aimmode::sway();
        let half = (crate::aimmode::fov(crate::weapons::base_fov()).to_radians() * 0.5).tan();
        (s.x * 1000.0 / 1024.0 / half * w * 0.5, -s.y * 1000.0 / 1024.0 / half * w * 0.5)
    };
    let (x, y) = ((w * 0.5 + sx).floor() - 1.0, (h * 0.5 + sy).floor() - 1.0);

    // TraceLOS from the eye: what are we pointing at?
    let eye = bevy_to_ue(cam.translation.to_array());
    let eye = DVec3::new(eye[0] as f64, eye[1] as f64, eye[2] as f64);
    let f = cam.forward().as_vec3();
    let dir = DVec3::new(f.x as f64, f.z as f64, f.y as f64).normalize();
    let world = World {
        level: &level.0,
        blockers: &blockers.list,
        ignore: None,
        pushable: None,
        movers: Some(&mv.rt),
    };
    let hit = world.trace(eye, eye + dir * 8000.0, DVec3::splat(0.5));
    let mut color = Color::srgb_from_array(crate::access::crosshair_color());
    let mut target_dist = None;
    ON_ENEMY.store(false, std::sync::atomic::Ordering::Relaxed);
    AIMED.store(0, std::sync::atomic::Ordering::Relaxed);
    // TraceLOS also takes breakable DeusExMovers (the training range's glass targets): the nearest such mover
    // in front of whatever else the line hits.
    let mover_target = crate::movers::mover_on_line(&level.0, &mv.rt, eye, eye + dir * 8000.0).filter(|&(i, f)| {
        // The world trace stops its 0.5-unit box short of the mover's face; the mover line has no extent.
        f <= hit.fraction + 4.0 / 8000.0 && {
            let rt = &mv.rt[i];
            let p = &level.0.actors[level.0.movers[i].actor].props;
            rt.breakable.unwrap_or(matches!(find(p, "bBreakable"), Some(unreal_pkg::props::Value::Bool(true))))
        }
    });
    if env_on!("DXVIEW_AIMLOG") {
        let any = crate::movers::mover_on_line(&level.0, &mv.rt, eye, eye + dir * 8000.0);
        println!("AIM hit {:.1} actor {:?} mover {:?} target {:?}", hit.fraction * 8000.0, hit.actor, any.map(|(i, f)| (i, f * 8000.0)), mover_target.map(|m| m.0));
    }
    // Birds and fish are pawns in the original (Animal): the crosshair turns green and the brackets show on them.
    let critter = crate::critters::trace_birds(eye, eye + dir * 8000.0).filter(|&(_, f)| f <= hit.fraction && mover_target.is_none_or(|m| f < m.1));
    if let Some((_, f)) = critter {
        target_dist = Some(8000.0 * f);
        color = Color::srgb_from_array(crate::access::friendly());
    } else if let Some((_, f)) = mover_target {
        target_dist = Some(8000.0 * f);
    } else if let Some(b) = hit.actor {
        target_dist = Some(8000.0 * hit.fraction);
        let a = &level.0.actors[blockers.list[b].actor];
        // Light and sound as cover: a rival player in the dark doesn't turn the crosshair.
        let unseen = npcs.iter().find(|n| n.blocker == b).and_then(|n| n.net_player).is_some_and(crate::cover::hidden);
        if find(&a.props, "GroundSpeed").is_some() && !unseen {
            let hostile = npcs
                .iter()
                .find(|n| n.blocker == b)
                .map(|n| n.hates("Player"))
                .unwrap_or(false);
            ON_ENEMY.store(hostile, std::sync::atomic::Ordering::Relaxed);
            AIMED.store(b + 1, std::sync::atomic::Ordering::Relaxed);
            color = if hostile {
                Color::srgb_from_array(crate::access::hostile())
            } else {
                Color::srgb_from_array(crate::access::friendly())
            };
        }
    }
    // An overhaul may show where a grenade in hand would stick, and a device in the multitool's far reach, in blue.
    if setting!("their:bWallPlacementCrosshair") > 0.5 && weapons.held.as_ref().is_some_and(|hd| hd.stats.thrown()) {
        // (As it is placed: weapons/shots.rs.)
        let bare = World { level: &level.0, blockers: &[], ignore: None, pushable: None, movers: Some(&mv.rt) };
        if bare.trace(eye, eye + dir * 32.0, DVec3::ZERO).fraction < 1.0 {
            color = Color::srgb(0.15, 0.5, 1.0);
        }
    }
    // Controller Aim Assist's pull: the nearest enemy in the cone he can see.
    if crate::access::pull_on() {
        let right = DVec3::new(-dir.y, dir.x, 0.0).normalize_or_zero();
        let up = dir.cross(right) * -1.0;
        let up = if up.z < 0.0 { -up } else { up };
        let mut best: Option<Vec2> = None;
        for n in npcs.iter().filter(|n| n.state != crate::ai::NpcState::Dead && n.hates("Player")) {
            let Some(b) = blockers.list.get(n.blocker) else { continue };
            // (The chest: a little over the middle.)
            let to = b.center + DVec3::Z * b.height * 0.25 - eye;
            let far = to.length();
            if !(40.0..4000.0).contains(&far) || to.dot(dir) <= 0.0 {
                continue;
            }
            let t = to / far;
            let a = Vec2::new(t.dot(right).asin() as f32, t.dot(up).asin() as f32);
            if a.length() < crate::access::PULL_CONE && best.is_none_or(|q| a.length() < q.length()) {
                let h = world.trace(eye, eye + to, DVec3::ZERO);
                if h.actor == Some(n.blocker) || h.fraction > 0.98 {
                    best = Some(a);
                }
            }
        }
        crate::access::set_target(best);
    }
    // The scope and binocular views hide the crosshair (DeusExScopeView.ActivateView).
    let zoomed = zoom.0.is_some();
    // (On a live terminal's screen the screen draws its own cursor where the crosshair is.)
    let menu = crate::inventory_screen::screen_open() || crate::consys::third_person() || crate::cinematic::active() || crate::diegetic::live_on_screen();
    for (mut img, mut node, size, mut vis) in &mut cross {
        // (Reading a datacube hides the crosshair: InformationDevices.Frob, SetCrosshair(False).)
        let reading = crate::info::reading() || crate::radish::active();
        vis.set_if_neq(if zoomed || menu || reading || ph.dead || !crate::settings::crosshairs() { Visibility::Hidden } else { Visibility::Inherited });
        let col = color.with_alpha(color.alpha() * crate::hudfade::alpha());
        if img.color != col {
            img.color = col;
        }
        // (Whole pixels: the original's art is a few lines, blurred by a half step.)
        let big = (crate::access::crosshair_scale() * px * win.scale_factor()).round().max(1.0) / win.scale_factor();
        let (cw, ch) = (size.0 * big, size.1 * big);
        crate::uinode::set_rect(&mut node, (w * px - cw) * 0.5 + sx * px, (h * px - ch) * 0.5 + sy * px, cw, ch);
    }

    // Brackets only for ranged weapons with a target in range. Looking through a rifle scope they always show,
    // sized by the accuracy that drives the scope's sway, so they close in as the aim steadies.
    let scoped = zoomed
        && !crate::scope::diegetic()
        && weapons.held.as_ref().is_some_and(|h| {
            h.stats.has_scope && h.stats.class != "Binoculars"
        });
    let modern = crate::aimmode::on()
        && !zoomed
        && !menu
        && weapons.held.as_ref().is_some_and(|hd| !hd.stats.hand_to_hand && !hd.stats.item);
    let show = modern
        || !menu && scoped
        || (!zoomed
            && !menu
            && match (weapons.held.as_ref(), target_dist) {
                (Some(hd), Some(d)) => {
                    !hd.stats.hand_to_hand && !hd.stats.item && hd.stats.max_range as f64 >= d
                }
                (Some(hd), None) => setting!("their:bAlwaysShowBloom") > 0.5 && !hd.stats.hand_to_hand && !hd.stats.item,
                _ => false,
            });
    // (An overhaul may leave them out once the aim is perfect.)
    let show = show && !(crate::overhaul::active() && setting!("their:bFullAccuracyCrosshair") < 0.5 && aim.accuracy <= 0.01);
    let acc = if scoped { aim.sway } else { aim.accuracy };
    let mut mult = (acc * 80.0 * (w / 640.0)).clamp(CORNER, 80.0);
    mult = mult.max(CORNER + 4.0);
    if acc == 0.0 {
        mult = CORNER;
    }
    let c = CORNER;
    let half = ((c - 1.0) / 2.0).floor();
    // (left, top, width, height) of the eight strokes, as AugmentationDisplayWindow draws them.
    let boxes = [
        (x, y - mult, 1.0, c),
        (x, y + mult - c, 1.0, c),
        (x - half, y - mult, c, 1.0),
        (x - half, y + mult, c, 1.0),
        (x - mult, y, c, 1.0),
        (x + mult - c, y, c, 1.0),
        (x - mult, y - half, 1.0, c),
        (x + mult, y - half, 1.0, c),
    ];
    // (Written only when they differ: a changed Node runs Bevy's UI layout again.)
    for (br, mut node, mut bg, mut vis) in &mut brackets {
        vis.set_if_neq(if show { Visibility::Inherited } else { Visibility::Hidden });
        if !show {
            continue;
        }
        let (l, t, bw, bh) = boxes[br.index];
        let o = if br.shadow { 1.0 } else { 0.0 };
        crate::uinode::set_rect(&mut node, (l + o) * px, (t + o) * px, bw * px, bh * px);
        let fade = crate::hudfade::alpha();
        let want = if br.shadow { Color::BLACK.with_alpha(fade) } else { color.with_alpha(color.alpha() * fade) };
        if bg.0 != want {
            bg.0 = want;
        }
    }
}

/// Which picture a scope-overlay node shows.
#[derive(Component, Clone, Copy, PartialEq)]
pub enum ScopePart {
    /// One of the four black borders around the view.
    Border(u8),
    /// Binocular view/crosshair halves (0, 1) or the rifle scope view/crosshair.
    Binoc {
        cross: bool,
        half: u8,
    },
    Scope {
        cross: bool,
    },
}

fn ui_image(images: &mut Assets<Image>, w: u32, h: u32, data: Vec<u8>) -> Handle<Image> {
    let mut img = Image::new(
        Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    img.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor::linear());
    images.add(img)
}

/// DeusExScopeView: black borders round a 256-high window (512 wide for binoculars), the view texture drawn
/// modulated (here: black with alpha = 1 - 2 x grey, since it only darkens) and the crosshair masked in the HUD
/// header colour (white in the default theme).
pub fn spawn_scope_overlay(
    commands: &mut Commands,
    assets: &mut RuntimeAssets,
    images: &mut Assets<Image>,
) {
    let mut modulated = |name: &str, images: &mut Assets<Image>| {
        assets.lib.load(name).map(|(t, mips)| {
            let m = &t.mips[0];
            let data: Vec<u8> = mips[0]
                .chunks_exact(4)
                .flat_map(|c| {
                    let g = (c[0] as f32 + c[1] as f32 + c[2] as f32) / (3.0 * 255.0);
                    [0u8, 0, 0, ((1.0 - 2.0 * g).clamp(0.0, 1.0) * 255.0) as u8]
                })
                .collect();
            ui_image(images, m.width, m.height, data)
        })
    };
    let views = [
        (
            ScopePart::Binoc {
                cross: false,
                half: 0,
            },
            modulated("DeusExUI.UserInterface.HUDBinocularView_1", images),
        ),
        (
            ScopePart::Binoc {
                cross: false,
                half: 1,
            },
            modulated("DeusExUI.UserInterface.HUDBinocularView_2", images),
        ),
        (
            ScopePart::Scope { cross: false },
            modulated("DeusExUI.UserInterface.HUDScopeView", images),
        ),
    ];
    let mut masked = |name: &str, images: &mut Assets<Image>| {
        assets
            .lib
            .load_image_masked(name)
            .map(|t| ui_image(images, t.width, t.height, t.mips[0].clone()))
    };
    let crosses = [
        (
            ScopePart::Binoc {
                cross: true,
                half: 0,
            },
            masked("DeusExUI.UserInterface.HUDBinocularCrosshair_1", images),
        ),
        (
            ScopePart::Binoc {
                cross: true,
                half: 1,
            },
            masked("DeusExUI.UserInterface.HUDBinocularCrosshair_2", images),
        ),
        (
            ScopePart::Scope { cross: true },
            masked("DeusExUI.UserInterface.HUDScopeCrosshair", images),
        ),
    ];
    for i in 0..4u8 {
        commands.spawn((
            Node {
                position_type: PositionType::Absolute,
                ..default()
            },
            BackgroundColor(Color::BLACK),
            Visibility::Hidden,
            GlobalZIndex(-5),
            ScopePart::Border(i),
        ));
    }
    for (part, h) in views.into_iter().chain(crosses) {
        if let Some(h) = h {
            commands.spawn((
                ImageNode::new(h).with_mode(bevy::ui::widget::NodeImageMode::Stretch),
                Node {
                    position_type: PositionType::Absolute,
                    ..default()
                },
                Visibility::Hidden,
                GlobalZIndex(-5),
                part,
            ));
        }
    }
}

/// Show the binocular view while zoomed with binoculars in hand, the rifle scope while a scoped weapon is zoomed.
pub fn scope_overlay_system(
    windows: Query<&Window>,
    zoom: Res<crate::weapons::Zoom>,
    weapons: Res<Weapons>,
    mut q: Query<(&ScopePart, &mut Node, &mut Visibility)>,
) {
    let _prof = crate::prof::scope("hud::scope_overlay_system");
    let Some(win) = windows.iter().next() else {
        return;
    };
    let held = weapons.held.as_ref();
    let binocs = zoom.0.is_some() && held.is_some_and(|h| h.stats.class == "Binoculars");
    let scope = zoom.0.is_some() && !binocs && held.is_some_and(|h| h.stats.has_scope) && !crate::scope::diegetic();
    let s = ui_scale(win);
    let px = s / win.scale_factor();
    let (w, h) = (
        win.physical_width() as f32 / s,
        win.physical_height() as f32 / s,
    );
    let sw = if binocs { 512.0 } else { 256.0 };
    let sh = 256.0;
    let (fx, fy) = (((w - sw) / 2.0).floor(), ((h - sh) / 2.0).floor());
    for (part, mut node, mut vis) in &mut q {
        let (on, rect) = match *part {
            ScopePart::Border(i) => (
                binocs || scope,
                match i {
                    0 => (0.0, 0.0, w, fy),
                    1 => (0.0, fy + sh, w, h - fy - sh),
                    2 => (0.0, fy, fx, sh),
                    _ => (fx + sw, fy, w - fx - sw, sh),
                },
            ),
            ScopePart::Binoc { half, .. } => (binocs, (fx + 256.0 * half as f32, fy, 256.0, sh)),
            ScopePart::Scope { .. } => (scope, (fx, fy, 256.0, sh)),
        };
        vis.set_if_neq(if on { Visibility::Inherited } else { Visibility::Hidden });
        if on {
            crate::uinode::set_rect(&mut node, rect.0 * px, rect.1 * px, rect.2.max(0.0) * px, rect.3.max(0.0) * px);
        }
    }
}

/// The crosshair is on a hostile pawn (the red accuracy brackets): gamepad aim slowdown reads it.
static ON_ENEMY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// The pawn under the crosshair (its blocker + 1; 0 = none).
static AIMED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// The pawn (blocker) under the crosshair, if any.
pub fn aimed_pawn() -> Option<usize> {
    AIMED.load(std::sync::atomic::Ordering::Relaxed).checked_sub(1)
}

pub fn on_enemy() -> bool {
    ON_ENEMY.load(std::sync::atomic::Ordering::Relaxed)
}
