//! Diegetic Healing (setting DiegeticHealing, ours): with a medkit in hand, hold Alt (pad: LT) and the player's own
//! figure (JC as he is dressed) appears over the view, drawn in light (holo.rs): it breathes, turns a little toward the cursor, and wears
//! its health part by part. It opens on the part that needs it most. A small medkit stands for the cursor (mouse, or the
//! right stick); a tag beside the part under it says how it is and what a medkit would do, and a click (pad: A or RT)
//! treats that part - the light runs out along it as it mends. The inventory never opens and the game goes on. Let
//! go and it fades away. Without Alt the medkit is used the original's way (HealPlayer: the points spread from the head
//! down).

use crate::classic_hud::{ClassicHud, HudLayer};
use crate::uicanvas::{Canvas, HAlign, Style, VAlign};
use bevy::input::mouse::AccumulatedMouseMotion;
use bevy::prelude::*;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

/// Up (Alt held with a medkit) - mouse look and firing pause while it is.
static ACTIVE: AtomicBool = AtomicBool::new(false);
/// A click asked for a treatment: the part (persona order index + 1; 0 none), taken by the weapon system.
static USE: AtomicUsize = AtomicUsize::new(0);

pub fn active() -> bool {
    ACTIVE.load(Ordering::Relaxed)
}

/// The part a click chose (crate::ai::P_*), kept for the medkit's use once the weapon system takes the click.
static CHOSEN: AtomicUsize = AtomicUsize::new(0);

/// A click on a part asks for a medkit use: true once (the part waits for take_part()).
pub fn take_use() -> bool {
    let v = USE.swap(0, Ordering::Relaxed);
    CHOSEN.store(v, Ordering::Relaxed);
    v > 0
}

/// The part this medkit use treats (None = the original's HealPlayer spread).
pub fn take_part() -> Option<usize> {
    let v = CHOSEN.swap(0, Ordering::Relaxed);
    (v > 0).then(|| crate::persona::PARTS[v - 1])
}

const W: i32 = 470;
const H: i32 = 420;
/// The figure's place in the overlay (its picture is as wide and tall as holo::SPAN).
const FX: i32 = 92;
const FY: i32 = 8;
const FW: i32 = 286;
const FH: i32 = 400;
/// How long the light runs through a treated part, seconds.
const RUN: f32 = 0.9;

#[derive(Component)]
pub struct HealBody;
#[derive(Component)]
pub struct HealCursor;

#[derive(Component)]
pub struct HealFigure;

#[derive(Default)]
pub struct HealUi {
    holo: Option<crate::holo::Holo>,
    figure: Option<Handle<HudLayer>>,
    img: Option<Handle<Image>>,
    layer: Option<Handle<HudLayer>>,
    key: u64,
    alpha: f32,
    /// Seconds since it came up.
    up: f32,
    /// The cursor in overlay units.
    cur: Vec2,
    shown: bool,
    hover: Option<usize>,
    /// How strongly the part is pointed at (eases in).
    hot: f32,
    /// Each part's health as drawn (it catches up with the real one), and how far treatment has run through it.
    drawn: [f32; 6],
    was: [f32; 6],
    run: [f32; 6],
    /// (Screenshots: what treatments added to the pretended health.)
    test_add: [f32; 6],
}

/// A spot of the overlay in the figure's picture (0..1).
fn on_figure(p: Vec2) -> Vec2 {
    (p - Vec2::new(FX as f32, FY as f32)) / Vec2::new(FW as f32, FH as f32)
}

fn off_figure(p: Vec2) -> Vec2 {
    p * Vec2::new(FW as f32, FH as f32) + Vec2::new(FX as f32, FY as f32)
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn heal_ui_system(
    mut commands: Commands,
    time: Res<Time<Real>>,
    windows: Query<&Window>,
    (keys, mouse, motion): (Res<ButtonInput<KeyCode>>, Res<ButtonInput<MouseButton>>, Res<AccumulatedMouseMotion>),
    weapons: Res<crate::weapons::Weapons>,
    (ph, inv): (Res<crate::ai::PlayerHealth>, Res<crate::pickups::PlayerInventory>),
    mut hud: ResMut<ClassicHud>,
    mut assets: ResMut<crate::weapons::RuntimeAssets>,
    mut images: ResMut<Assets<Image>>,
    mut layers: ResMut<Assets<HudLayer>>,
    (mut meshes, mut holos, mut cams): (ResMut<Assets<Mesh>>, ResMut<Assets<crate::holo::HoloMaterial>>, Query<&mut Camera>),
    mut body: Query<(Entity, &mut Node, &mut Visibility, Has<HealFigure>), (Or<(With<HealBody>, With<HealFigure>)>, Without<HealCursor>)>,
    mut cursor: Query<(Entity, &mut Node, &mut Visibility, &mut ImageNode), (With<HealCursor>, Without<HealBody>, Without<HealFigure>)>,
    mut st: Local<HealUi>,
) {
    let Some(win) = windows.iter().next() else { return };
    let dt = time.delta_secs().min(0.1);
    let pad = crate::gamepad::frame();
    let medkit = weapons.held.as_ref().is_some_and(|h| crate::tnmitems::is_medkit(&h.stats.class));
    // DXVIEW_HEALUI=1 holds it up (screenshots).
    let held = keys.pressed(KeyCode::AltLeft) || keys.pressed(KeyCode::AltRight) || (pad.connected && pad.lt > 0.5) || env_on!("DXVIEW_HEALUI");
    let blocked = crate::menus::open() || crate::inventory_screen::screen_open() || crate::consys::third_person() || ph.dead;
    // (DXVIEW_HEALUI=80,60,30,100,15,0: shown as hurt like that, for screenshots.)
    let test: Vec<f32> = env_val!("DXVIEW_HEALUI").map(|v| v.split(',').filter_map(|x| x.parse().ok()).collect()).unwrap_or_default();
    let test: Vec<f32> = test.iter().enumerate().map(|(i, v)| v + st.test_add.get(i).copied().unwrap_or(0.0)).collect();
    let health: [f32; 6] =
        std::array::from_fn(|i| (test.get(i).filter(|_| test.len() == 6).copied().unwrap_or(ph.parts[crate::persona::PARTS[i]]) / 100.0).clamp(0.0, 1.0));
    // (The last medkit used, it stays until the part has mended.)
    let mending = st.shown && (0..6).any(|i| st.run[i] < 1.2 || health[i] > st.was[i] + 0.005 || (st.was[i] - st.drawn[i]).abs() > 0.01);
    let want = crate::bodyfx::diegetic_heal() && (medkit || mending) && held && !blocked;
    ACTIVE.store(want, Ordering::Relaxed);
    if want && (st.holo.is_none() || !st.shown && st.holo.as_ref().is_some_and(|h| h.who != crate::holo::who())) {
        if let Some(h) = st.holo.take() {
            h.remove(&mut commands);
        }
        st.holo = crate::holo::Holo::new(&mut commands, &mut images, &mut meshes, &mut holos, &mut assets);
        for (e, _, _, figure) in &body {
            if figure {
                commands.entity(e).try_despawn();
            }
        }
        if let Some(h) = &st.holo {
            let l = layers.add(HudLayer::new(h.image.clone()));
            st.figure = Some(l.clone());
            commands.spawn((HealFigure, MaterialNode(l), Node { position_type: PositionType::Absolute, ..default() }, Visibility::Hidden, GlobalZIndex(56)));
        }
    }
    if want && !st.shown && st.alpha <= 0.0 {
        st.up = 0.0;
        st.drawn = health;
        st.was = health;
        st.run = [2.0; 6];
        st.hover = None;
        // Opens on the part that needs it most (the chest when none does).
        let worst = (0..6).min_by(|&a, &b| health[a].total_cmp(&health[b])).filter(|&i| health[i] < 0.995).unwrap_or(1);
        st.cur = st.holo.as_ref().map_or(Vec2::ZERO, |h| off_figure(h.middle(worst)));
    }
    st.shown = want;
    st.up += dt;
    st.alpha = if want { (st.alpha + dt / 0.15).min(1.0) } else { (st.alpha - dt / 0.2).max(0.0) };
    let s = crate::hud::ui_scale(win).max(1.0) as i32;
    let k = s as f32 / win.scale_factor();
    if st.alpha <= 0.0 {
        for (_, _, mut v, _) in &mut body {
            v.set_if_neq(Visibility::Hidden);
        }
        if let Some(h) = &st.holo {
            h.show(&mut cams, false);
        }
        for (_, _, mut v, _) in &mut cursor {
            v.set_if_neq(Visibility::Hidden);
        }
        return;
    }
    // The cursor: the mouse, or the right stick (the left one still walks).
    if want {
        let mut d = motion.delta / (k * win.scale_factor()).max(0.1);
        if pad.connected {
            d += Vec2::new(pad.rs.x, -pad.rs.y) * 260.0 * dt;
        }
        st.cur = (st.cur + d).clamp(Vec2::ZERO, Vec2::new(W as f32, H as f32));
    }
    let hover = if want { st.holo.as_ref().and_then(|h| h.part_at(on_figure(st.cur))) } else { None };
    if hover != st.hover {
        if hover.is_some() && st.up > 0.2 {
            crate::sound::play_player("DeusExSounds.UserInterface.Menu_Focus", 0.25, 0.0);
        }
        st.hover = hover;
        st.hot = 0.0;
    }
    st.hot = (st.hot + dt / 0.12).min(1.0);
    if want && hover.is_some() && (mouse.just_pressed(MouseButton::Left) || pad.just.contains(&crate::gamepad::PadBtn::South) || pad.just.contains(&crate::gamepad::PadBtn::RT)) {
        if medkit && health[hover.unwrap()] < 0.995 {
            USE.store(hover.unwrap() + 1, Ordering::Relaxed);
            if !test.is_empty() {
                st.test_add[hover.unwrap()] += 30.0;
            }
        }
    }
    let pos = Vec2::new((win.width() - W as f32 * k) * 0.5, (win.height() - H as f32 * k) * 0.42);
    // The figure: health catches up with what it is, and what was just mended lights up.
    for i in 0..6 {
        if health[i] > st.was[i] + 0.005 {
            st.run[i] = 0.0;
        }
        st.was[i] = health[i];
        st.run[i] = (st.run[i] + dt / RUN).min(2.0);
        let d = health[i] - st.drawn[i];
        st.drawn[i] += d.signum() * d.abs().min(dt * 0.55);
    }
    let mut spot = None;
    {
        let st = &mut *st;
        if let Some(h) = &mut st.holo {
            // It turns a little toward the cursor, and sways on its own.
            let want_yaw = (st.cur.x / W as f32 - 0.5) * 0.9 + 0.10 * (st.up * 0.7).sin();
            h.yaw += (want_yaw - h.yaw) * (1.0 - (-dt * 5.0).exp());
            let mut p = crate::holo::HoloParams::default();
            for i in 0..6 {
                let c = crate::uicanvas::color_scaled(st.drawn[i]);
                let c = Color::srgb_u8(c[0], c[1], c[2]).to_linear();
                // (A part at nothing is black in the original's scale: a dull red here.)
                let c = if st.drawn[i] <= 0.0 { Vec3::new(0.30, 0.02, 0.02) } else { Vec3::new(c.red, c.green, c.blue) };
                p.part[i] = c.extend(st.run[i]);
            }
            p.now = Vec4::new(st.up, hover.map_or(-1.0, |i| i as f32), st.up / 0.32 * 2.1, st.hot);
            h.draw(&mut commands, &mut meshes, &mut holos, p);
            h.show(&mut cams, true);
            spot = hover.map(|i| off_figure(h.middle(i)));
        }
    }
    // The tag beside the part: redrawn when what it says or where it points changes.
    let kits: u32 = inv.0.items.iter().filter(|i| crate::tnmitems::is_medkit(&i.def.class)).map(|i| i.count).sum();
    let heals = (30.0 * crate::abilities::skill("SkillMedicine")).floor() as i32;
    let hp: Vec<i32> = if test.len() == 6 { test.iter().map(|v| *v as i32).collect() } else { crate::persona::PARTS.iter().map(|&p| ph.parts[p].max(0.0).round() as i32).collect() };
    let at = spot.map(|p| ((p.x * 0.5).round() as i32 * 2, (p.y * 0.5).round() as i32 * 2));
    let open = (st.hot * 6.0).round() as i32;
    let key = {
        let mut h: u64 = 1469598103934665603;
        let (x, y) = at.unwrap_or_default();
        for v in hp.iter().map(|v| *v as u64).chain([
            hover.map_or(99, |h| h as u64),
            s as u64,
            crate::gamepad::pad_in_use() as u64,
            crate::uicanvas::hd_epoch() as u64,
            x as u64,
            y as u64,
            open as u64,
            kits as u64,
        ]) {
            h ^= v;
            h = h.wrapping_mul(1099511628211);
        }
        h
    };
    if key != st.key || st.img.is_none() || !body.iter().any(|b| !b.3) {
        st.key = key;
        let mut c = Canvas::new(W, H, s);
        let (frame, dim, bright) = (crate::menuui::h_col(0), crate::menuui::h_col(8), crate::menuui::h_col(7));
        let font = hud.font(&mut assets, "FontMenuSmall_DS");
        if let (Some(f), Some(i), Some((x, y))) = (font.as_ref(), hover, at) {
            // Its own left and right stand on ours, as it faces us: tags on the near side.
            let left = matches!(i, 2 | 4);
            let (bw, bh) = (128, 46);
            let bx = if left { 2 } else { W - bw - 2 };
            let by = (y - bh / 2).clamp(2, H - bh - 30);
            // The line runs out to it as it opens.
            let edge = if left { bx + bw } else { bx };
            let end = x + (edge - x) * open / 6;
            c.fill(x.min(end), y, (x - end).abs().max(1), 1, Style::Normal, frame);
            c.fill(x - 2, y - 2, 5, 5, Style::Normal, frame);
            c.fill(x - 1, y - 1, 3, 3, Style::Normal, bright);
            if open >= 4 {
                c.shade(bx, by, bw, bh, 0.62);
                c.fill(edge - left as i32, by, 1, bh, Style::Normal, frame);
                let (tx, tw) = (bx + 7, bw - 14);
                c.text(f, tx, by + 4, tw, 12, HAlign::Left, VAlign::Center, bright, crate::persona::PART_TITLES[i].1);
                c.text(f, tx, by + 4, tw, 12, HAlign::Right, VAlign::Center, bright, &format!("{}%", hp[i]));
                // How it is, and how far a medkit would bring it.
                let now = (hp[i].min(100) * tw + 50) / 100;
                let after = ((hp[i] + if kits > 0 { heals } else { 0 }).min(100) * tw + 50) / 100;
                let col = crate::uicanvas::color_scaled(hp[i] as f32 / 100.0);
                c.fill(tx, by + 20, tw, 4, Style::Normal, [26, 28, 32]);
                c.fill(tx, by + 20, after, 4, Style::Normal, col.map(|v| v / 3 + 20));
                c.fill(tx, by + 20, now, 4, Style::Normal, col);
                let text = if hp[i] >= 100 {
                    "Nothing to treat".to_string()
                } else if kits == 0 {
                    "No medkits left".to_string()
                } else {
                    let how = if crate::gamepad::pad_in_use() { "A" } else { "Click" };
                    format!("{how}: +{} ({kits} left)", heals.min(100 - hp[i]))
                };
                c.text(f, tx, by + 29, tw, 12, HAlign::Left, VAlign::Center, dim, &text);
            }
        }
        let (pw, ph_) = ((W * s) as u32, (H * s) as u32);
        let fits = st.img.as_ref().and_then(|h| images.get(h)).is_some_and(|im| im.width() == pw && im.height() == ph_);
        if fits {
            if let Some(mut im) = st.img.as_ref().and_then(|h| images.get_mut(h)) {
                im.data = Some(c.to_rgba8());
            }
        } else {
            {
                let im = images.add(Image::new(
                    bevy::render::render_resource::Extent3d { width: pw, height: ph_, depth_or_array_layers: 1 },
                    bevy::render::render_resource::TextureDimension::D2,
                    c.to_rgba8(),
                    bevy::render::render_resource::TextureFormat::Rgba8UnormSrgb,
                    bevy::asset::RenderAssetUsages::RENDER_WORLD | bevy::asset::RenderAssetUsages::MAIN_WORLD,
                ));
                st.img = Some(im.clone());
                for (e, _, _, figure) in &body {
                    if !figure {
                        commands.entity(e).try_despawn();
                    }
                }
                let layer = layers.add(HudLayer::new(im));
                st.layer = Some(layer.clone());
                commands.spawn((HealBody, MaterialNode(layer), Node { position_type: PositionType::Absolute, ..default() }, Visibility::Hidden, GlobalZIndex(57)));
            }
        }
    }
    for h in [st.layer.as_ref(), st.figure.as_ref()].into_iter().flatten() {
        if layers.get(h).is_some_and(|l| (l.gamma.y - st.alpha).abs() > 1e-3) {
            if let Some(mut l) = layers.get_mut(h) {
                l.gamma.y = st.alpha;
            }
        }
    }
    for (_, mut nd, mut v, figure) in &mut body {
        let (x, y, w, h) = if figure { (FX, FY, FW, FH) } else { (0, 0, W, H) };
        crate::uinode::set_rect(&mut nd, pos.x + x as f32 * k, pos.y + y as f32 * k, w as f32 * k, h as f32 * k);
        v.set_if_neq(Visibility::Inherited);
    }
    // The medkit cursor (its belt icon at half size, the hot spot at its centre).
    if cursor.is_empty() {
        if let Some(t) = hud.tex(&mut assets, "DeusExUI.Icons.BeltIconMedKit") {
            let px: Vec<u8> = t.px.iter().flatten().copied().collect();
            let im = images.add(Image::new(
                bevy::render::render_resource::Extent3d { width: t.w, height: t.h, depth_or_array_layers: 1 },
                bevy::render::render_resource::TextureDimension::D2,
                px,
                bevy::render::render_resource::TextureFormat::Rgba8UnormSrgb,
                bevy::asset::RenderAssetUsages::RENDER_WORLD,
            ));
            commands.spawn((HealCursor, ImageNode::new(im), Node { position_type: PositionType::Absolute, ..default() }, Visibility::Hidden, GlobalZIndex(58)));
        }
        return;
    }
    for (_, mut nd, mut v, mut img) in &mut cursor {
        let size = 32.0 * k;
        nd.left = Val::Px(pos.x + st.cur.x * k - size * 0.5);
        nd.top = Val::Px(pos.y + st.cur.y * k - size * 0.5);
        nd.width = Val::Px(size);
        nd.height = Val::Px(size);
        img.color = Color::srgba(1.0, 1.0, 1.0, if medkit { st.alpha } else { 0.0 });
        v.set_if_neq(if want { Visibility::Inherited } else { Visibility::Hidden });
    }
}
