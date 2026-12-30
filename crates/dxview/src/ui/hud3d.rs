//! 3D HUD (setting Hud3D, ours): the player as a small figure of light in the health display instead of its flat outline,
//! turning as he turns; the item in hand as a model that comes round to face you in its belt slot; the compass as a drum
//! (compass_drum). The windows are the original's. Drawn by a little renderer of triangles on a worker thread a few times
//! a second, not by cameras: the HUD is up all the time, and each camera costs every frame.

use crate::classic_hud::{ClassicHud, HudLayer};
use crate::items_view::{pose_for, Pose, Sitter};
use crate::uicanvas::{Canvas, HAlign, Rgb, UiTex, VAlign};
use bevy::prelude::*;
use bevy::tasks::{AsyncComputeTaskPool, Task};
use std::sync::{Arc, Mutex};

pub fn on() -> bool {
    setting!("Hud3D") > 0.5
}

/// One triangle: corners, their normals, texture coordinates, its skin, and the body part it belongs to.
#[derive(Clone)]
pub struct Tri {
    pub p: [Vec3; 3],
    pub n: [Vec3; 3],
    pub uv: [Vec2; 3],
    pub skin: Option<Arc<UiTex>>,
    pub part: u8,
}

/// How it is lit: as a thing under a lamp, or as a figure of light with each part's colour.
#[derive(Clone)]
enum Light {
    Lamp,
    Glow([Vec3; 6]),
}

/// A finished picture: device pixels, colour (display space, not multiplied) and coverage.
pub struct Picture {
    pub w: usize,
    pub px: Vec<[f32; 4]>,
}

/// `tris` turned by `turn`, `scale` pixels a unit, `middle` (a point of the turned model) at `at` (pixels, y down).
#[allow(clippy::too_many_arguments)]
fn render(tris: &[Tri], turn: Mat3, scale: f32, middle: Vec3, at: Vec2, w: usize, h: usize, light: &Light) -> Picture {
    // (Three by three samples a pixel.)
    const F: usize = 3;
    let (sw, sh) = (w * F, h * F);
    let mut buf: Vec<(f32, Vec3)> = vec![(f32::MIN, Vec3::ZERO); sw * sh];
    let k = scale * F as f32;
    let key = Vec3::new(-0.45, 0.70, 0.62).normalize();
    for t in tris {
        let v = t.p.map(|p| (turn * p - middle) * k);
        let s = v.map(|p| Vec2::new(at.x * F as f32 + p.x, at.y * F as f32 - p.y));
        let area = (s[1] - s[0]).perp_dot(s[2] - s[0]);
        if area.abs() < 1e-4 {
            continue;
        }
        let lo = s[0].min(s[1]).min(s[2]).floor().max(Vec2::ZERO);
        let hi = s[0].max(s[1]).max(s[2]).ceil().max(Vec2::ZERO);
        let n = t.n.map(|n| turn * n);
        for y in lo.y as usize..(hi.y as usize).min(sh) {
            for x in lo.x as usize..(hi.x as usize).min(sw) {
                let p = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
                let a = (s[2] - s[1]).perp_dot(p - s[1]) / area;
                let b = (s[0] - s[2]).perp_dot(p - s[2]) / area;
                let c = 1.0 - a - b;
                if a < -1e-3 || b < -1e-3 || c < -1e-3 {
                    continue;
                }
                let z = v[0].z * a + v[1].z * b + v[2].z * c;
                let spot = &mut buf[y * sw + x];
                if z <= spot.0 {
                    continue;
                }
                let mut colour = Vec3::splat(0.5);
                if let Some(t2) = &t.skin {
                    let q = t.uv[0] * a + t.uv[1] * b + t.uv[2] * c;
                    let px = t2.px[(((q.y.rem_euclid(1.0) * t2.h as f32) as u32 % t2.h) * t2.w + (q.x.rem_euclid(1.0) * t2.w as f32) as u32 % t2.w) as usize];
                    if px[3] < 128 {
                        continue;
                    }
                    colour = Vec3::new(px[0] as f32, px[1] as f32, px[2] as f32) / 255.0;
                }
                let mut n = (n[0] * a + n[1] * b + n[2] * c).normalize_or(Vec3::Z);
                if n.z < 0.0 {
                    n = -n;
                }
                let rim = (1.0 - n.z).powi(2);
                *spot = (
                    z,
                    match light {
                        Light::Lamp => colour * (0.72 + 0.10 * n.z + 0.42 * n.dot(key).max(0.0)) + Vec3::splat(0.16 * n.dot(Vec3::new(key.x * 0.5, key.y * 0.5, 0.82)).max(0.0).powi(24) + 0.07 * rim),
                        Light::Glow(parts) => {
                            let l = colour.dot(Vec3::new(0.30, 0.59, 0.11));
                            parts[t.part.min(5) as usize] * (0.16 + 0.52 * n.dot(key).max(0.0).powi(2) + 0.42 * l + 0.75 * rim) + Vec3::splat(0.22 * rim * rim)
                        }
                    },
                );
            }
        }
    }
    let px = (0..w * h)
        .map(|i| {
            let (x, y) = (i % w * F, i / w * F);
            let (mut sum, mut n) = (Vec3::ZERO, 0.0f32);
            for dy in 0..F {
                for dx in 0..F {
                    let s = buf[(y + dy) * sw + x + dx];
                    if s.0 > f32::MIN {
                        sum += s.1.min(Vec3::ONE);
                        n += 1.0;
                    }
                }
            }
            (sum / n.max(1.0)).extend(n / (F * F) as f32).to_array()
        })
        .collect();
    Picture { w, px }
}

/// The box of the health display's outline on its window.
pub const BODY: (i32, i32, i32, i32) = (22, 13, 38, 70);
/// A belt slot's picture.
const ICON: (i32, i32) = (42, 37);

static BODY_NOW: Mutex<Option<(u64, Arc<Picture>)>> = Mutex::new(None);
static HELD_NOW: Mutex<Option<String>> = Mutex::new(None);

/// The figure for the health display, and a number that changes with it (None: the flat outline is drawn).
pub fn body() -> Option<(u64, Arc<Picture>)> {
    if !on() {
        return None;
    }
    BODY_NOW.lock().ok().and_then(|b| b.clone())
}

/// The class whose picture on the belt is a model now.
pub fn held() -> Option<String> {
    if !on() {
        return None;
    }
    HELD_NOW.lock().ok().and_then(|b| b.clone())
}

#[derive(Default)]
pub struct State {
    who: Option<(String, u8, u64)>,
    figure: Option<Arc<Vec<Tri>>>,
    body_task: Option<Task<Picture>>,
    /// What the figure on show was drawn for: colours, turn (steps), size.
    body_for: Option<([Rgb; 6], i32, i32)>,
    made: u64,
    last_yaw: Option<f32>,
    lag: f32,
    /// The held item: class, the model once found (None: has none), since when it has been in hand.
    class: Option<String>,
    posing: Option<(String, Task<Option<Pose>>, Arc<Vec<Tri>>)>,
    item: Option<(String, Option<(Pose, Arc<Vec<Tri>>)>)>,
    since: f32,
    item_task: Option<(String, Task<Picture>)>,
    node: Option<(Entity, Handle<Image>, Handle<HudLayer>, i32)>,
    clock: f32,
    gen: u64,
}

#[derive(Component)]
pub struct HeldNode;

/// A class's model as triangles, lying in the world as it does (metres).
fn model(class: &str, assets: &mut crate::weapons::RuntimeAssets, hud: &mut ClassicHud) -> Option<Vec<Tri>> {
    use unreal_pkg::props::Value;
    let d = assets.classes.defaults(class);
    let path = |n: &str| {
        d.iter().find(|p| p.name.eq_ignore_ascii_case(n)).and_then(|p| match &p.value {
            Value::Path(v) if v != "None" && !v.is_empty() => Some(v.clone()),
            _ => None,
        })
    };
    let mesh = path("PickupViewMesh").or_else(|| path("Mesh")).or_else(|| path("ThirdPersonMesh"))?;
    let (m, pkg) = dx_level::actors::load_mesh(&assets.classes, &mesh)?;
    let mut names: Vec<String> = Vec::new();
    let parts = {
        let (lib, classes) = (&mut assets.lib, &assets.classes);
        let mut resolve = |t: &str| {
            let i = names.iter().position(|x| x == t).unwrap_or_else(|| {
                names.push(t.to_string());
                names.len() - 1
            });
            Some((i, lib.info(t).is_some_and(|i| i.2)))
        };
        dx_level::actors::mesh_parts(&m, &pkg, classes, &d, 0, false, 1.0, 0, &mut resolve)
    };
    let map = |p: [f32; 3]| Vec3::from(dx_level::ue_to_bevy(p));
    let mut tris = Vec::new();
    for p in &parts {
        if !matches!(p.class, dx_level::SurfaceClass::Opaque | dx_level::SurfaceClass::Masked) {
            continue;
        }
        let skin = p.texture.and_then(|i| hud.tex(assets, &names[i])).filter(|t| t.w > 0 && t.h > 0 && t.px.len() == (t.w * t.h) as usize);
        for t in p.indices.chunks_exact(3) {
            let t = [t[0] as usize, t[1] as usize, t[2] as usize];
            tris.push(Tri { p: t.map(|i| map(p.positions[i])), n: t.map(|i| (map(p.normals[i]) - map([0.0; 3])).normalize_or(Vec3::Y)), uv: t.map(|i| Vec2::from(p.uvs[i])), skin: skin.clone(), part: 0 });
        }
    }
    (!tris.is_empty()).then_some(tris)
}

/// Sixteen turns' worth of steps the figure's turn is drawn in.
const STEPS: f32 = 40.0;

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn hud3d_system(
    mut commands: Commands,
    time: Res<Time>,
    mut st: Local<State>,
    (mut images, mut layers): (ResMut<Assets<Image>>, ResMut<Assets<HudLayer>>),
    (mut assets, mut hud): (ResMut<crate::weapons::RuntimeAssets>, ResMut<ClassicHud>),
    (weapons, inv): (Res<crate::weapons::Weapons>, Res<crate::pickups::PlayerInventory>),
    window: Single<&Window>,
    cam: Single<&Transform, With<crate::FlyCam>>,
    windows: Query<(&crate::classic_hud::HudWindow, &Node, &Visibility, &MaterialNode<HudLayer>), Without<HeldNode>>,
    mut nodes: Query<(&mut Node, &mut Visibility), With<HeldNode>>,
) {
    let st = &mut *st;
    let hide = |nodes: &mut Query<(&mut Node, &mut Visibility), With<HeldNode>>| {
        for (_, mut v) in nodes.iter_mut() {
            v.set_if_neq(Visibility::Hidden);
        }
    };
    if !on() {
        if st.figure.is_some() || st.item.is_some() || st.class.is_some() {
            let node = st.node.take();
            *st = State { node, made: st.made, ..default() };
            if let (Ok(mut b), Ok(mut h)) = (BODY_NOW.lock(), HELD_NOW.lock()) {
                *b = None;
                *h = None;
            }
        }
        hide(&mut nodes);
        return;
    }
    let dt = time.delta_secs().min(0.1);
    st.clock += dt;
    let s = crate::hud::ui_scale(&window) as i32;
    let pool = AsyncComputeTaskPool::get();
    let rect_of = |name: &str| {
        windows.iter().find(|w| w.0.is(name) && *w.2 != Visibility::Hidden).map(|(_, n, _, m)| {
            let px = |v: Val| if let Val::Px(p) = v { p } else { 0.0 };
            (px(n.left), px(n.top), px(n.width), px(n.height), m.0.clone())
        })
    };

    // ---- the figure
    let who = crate::holo::who();
    if st.who.as_ref() != Some(&who) {
        st.who = Some(who);
        st.figure = crate::holo::still(&mut assets, &mut hud).map(Arc::new);
        st.body_for = None;
    }
    if let Some(p) = st.body_task.take_if(|t| t.is_finished()).map(bevy::tasks::block_on) {
        st.made += 1;
        if let Ok(mut b) = BODY_NOW.lock() {
            *b = Some((st.made, Arc::new(p)));
        }
    }
    // He turns with you, a little behind.
    let f = cam.forward();
    let yaw = f.x.atan2(f.z);
    let turned = st.last_yaw.replace(yaw).map_or(0.0, |l| (yaw - l + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI);
    st.lag = ((st.lag + turned * 0.9) * (-dt * 3.0).exp()).clamp(-1.1, 1.1);
    if rect_of("Hit").is_some() && st.body_task.is_none() {
        if let Some(fig) = &st.figure {
            let want = (hud.part_colours(), (st.lag * STEPS / std::f32::consts::TAU).round() as i32, s);
            if st.body_for != Some(want) {
                st.body_for = Some(want);
                let fig = fig.clone();
                let (w, h) = ((BODY.2 * s) as usize, (BODY.3 * s) as usize);
                st.body_task = Some(pool.spawn(async move {
                    // (Our order here is persona's; the colours come head, torso, left arm, right, left leg, right.)
                    let c = |i: usize| Vec3::from(want.0[i].map(|v| v as f32 / 255.0));
                    let dull = |v: Vec3| if v.max_element() < 0.08 { Vec3::new(0.42, 0.05, 0.05) } else { v };
                    let parts = [c(0), c(1), c(3), c(2), c(5), c(4)].map(dull);
                    let turn = Mat3::from_rotation_y(want.1 as f32 * std::f32::consts::TAU / STEPS);
                    // (1.9 m in the height.)
                    render(&fig, turn, h as f32 / 1.92, Vec3::new(0.0, 0.93, 0.0), Vec2::new(w as f32, h as f32) * 0.5, w, h, &Light::Glow(parts))
                }));
            }
        }
    }

    // ---- what is in hand
    let gen = unreal_pkg::classes::override_generation();
    if st.gen != gen {
        st.gen = gen;
        st.item = None;
        st.posing = None;
        st.class = None;
    }
    let class = weapons.held.as_ref().map(|h| h.stats.class.clone());
    let slot = class.as_ref().and_then(|c| (0..inv.0.belt_slots()).find(|&b| inv.0.belt[b].and_then(|i| inv.0.items.get(i)).is_some_and(|i| i.def.class == *c)));
    let class = class.filter(|_| slot.is_some());
    if st.class != class {
        st.class = class.clone();
        st.since = 0.0;
        st.posing = None;
        st.item_task = None;
        if let Ok(mut h) = HELD_NOW.lock() {
            *h = None;
        }
        if let Some(c) = &class {
            if st.item.as_ref().is_none_or(|i| i.0 != *c) {
                st.item = None;
                let icon = inv.0.items.iter().find(|i| i.def.class == *c).and_then(|i| i.def.icon.clone()).and_then(|p| hud.tex(&mut assets, &p));
                match (model(c, &mut assets, &mut hud), icon) {
                    (Some(tris), Some(t)) => {
                        let (w, h) = ((ICON.0 as usize).min(t.w as usize), (ICON.1 as usize).min(t.h as usize));
                        let picture = (0..w * h)
                            .map(|i| t.px[i / w * t.w as usize + i % w])
                            .map(|p| (p[3] > 127).then(|| Vec3::new(p[0] as f32, p[1] as f32, p[2] as f32) / 255.0))
                            .collect();
                        let sitter = Sitter { tris: tris.iter().map(|t| (t.p, t.uv, t.skin.clone())).collect(), w, h, picture };
                        st.posing = Some((c.clone(), pool.spawn(async move { pose_for(&sitter) }), Arc::new(tris)));
                    }
                    _ => st.item = Some((c.clone(), None)),
                }
            }
        }
    }
    if st.posing.as_ref().is_some_and(|p| p.1.is_finished()) {
        let (c, task, tris) = st.posing.take().unwrap();
        let pose = bevy::tasks::block_on(task).filter(|p| p.fit > 0.35);
        st.item = Some((c, pose.map(|p| (p, tris))));
        st.since = 0.0;
    }
    let belt = rect_of("Belt");
    let (Some(slot), Some(belt), Some(class)) = (slot, belt, class) else {
        hide(&mut nodes);
        return;
    };
    st.since += dt;
    if let Some((c, task)) = st.item_task.take_if(|t| t.1.is_finished()) {
        if c == class {
            let pic = bevy::tasks::block_on(task);
            let mut canvas = Canvas::new(ICON.0, ICON.1, s);
            canvas.lay(0, 0, pic.w, &pic.px);
            // What the belt writes over its picture.
            if let Some(f) = hud.font(&mut assets, "FontTiny") {
                let text = hud.belt_text(&mut assets, slot, &inv);
                let grey = [200, 200, 200];
                canvas.text(&f, 0, 29, 42, 8, HAlign::Center, VAlign::Center, grey, &text);
                canvas.text(&f, 36, 0, 6, 7, HAlign::Right, VAlign::Center, grey, &slot.to_string());
            }
            let bytes = canvas.to_rgba8();
            let size = UVec2::new((ICON.0 * s) as u32, (ICON.1 * s) as u32);
            if st.node.is_none() {
                let im = images.add(crate::inventory_screen::blank(size.x, size.y));
                let l = layers.add(HudLayer::new(im.clone()));
                let e = commands
                    .spawn((HeldNode, crate::loader::Persist, MaterialNode(l.clone()), Node { position_type: PositionType::Absolute, ..default() }, Visibility::Hidden, GlobalZIndex(-2), ZIndex(2)))
                    .id();
                st.node = Some((e, im, l, s));
            }
            let (_, im, l, was) = st.node.as_mut().unwrap();
            if let Some(mut i) = images.get_mut(&*im) {
                if *was != s || i.width() != size.x {
                    *i = crate::inventory_screen::blank(size.x, size.y);
                    *was = s;
                }
                i.data = Some(bytes);
            }
            if let Some(m) = layers.get_mut(&*l) {
                m.into_inner();
            }
            if let Ok(mut h) = HELD_NOW.lock() {
                if h.as_ref() != Some(&class) {
                    *h = Some(class.clone());
                }
            }
        }
    }
    if let (Some((c, Some((pose, tris)))), true) = (&st.item, st.item_task.is_none()) {
        // It comes round to stand as its picture, then sways; drawn thirty times a second while it comes, then ten.
        let every = if st.since < 0.9 { 0.033 } else { 0.1 };
        if *c == class && st.clock >= every {
            st.clock = 0.0;
            let still = setting!("CameraShake") >= 1.5;
            let come = (1.0 - st.since / 0.75).clamp(0.0, 1.0);
            let yaw = if still { 0.0 } else { -2.4 * come * come * come + 0.28 * ((st.since - 0.75).max(0.0) * 0.9).sin() };
            let (tris, p) = (tris.clone(), *pose);
            let room = (ICON.0 as f32 * 0.5 / p.reach.max(1.0)).min(1.0);
            let k = p.scale * 0.94 * (1.0 - yaw.sin().abs() * (1.0 - room)) * s as f32;
            let at = Vec2::new(ICON.0 as f32 * 0.5 + p.off.x, ICON.1 as f32 * 0.5 + p.off.y) * s as f32;
            let r = Quat::from_rotation_x(0.10) * Quat::from_rotation_y(yaw);
            let (w, h) = ((ICON.0 * s) as usize, (ICON.1 * s) as usize);
            st.item_task = Some((class.clone(), pool.spawn(async move { render(&tris, Mat3::from_quat(r * p.turn), k, r * p.middle, at, w, h, &Light::Lamp) })));
        }
    }
    let up = held().as_ref() == Some(&class);
    if let Some((e, _, l, _)) = &st.node {
        if let Ok((mut n, mut v)) = nodes.get_mut(*e) {
            v.set_if_neq(if up { Visibility::Inherited } else { Visibility::Hidden });
            let (x, y) = crate::classic_hud::slot_place(slot, inv.0.belt_slots());
            let k = belt.3 / 69.0;
            crate::uinode::set_rect(&mut n, belt.0 + (x + 1) as f32 * k, belt.1 + (y + 3) as f32 * k, ICON.0 as f32 * k, ICON.1 as f32 * k);
        }
        // As faded as the belt is.
        let want = layers.get(&belt.4).map(|m| m.gamma);
        if let Some(g) = want.filter(|g| layers.get(l).is_some_and(|m| m.gamma != *g)) {
            if let Some(mut m) = layers.get_mut(l) {
                m.gamma = g;
            }
        }
    }
}

/// The compass's strip wrapped round a drum: for each of the window's `w` columns, which column of the strip shows there
/// (from the middle's) and how bright it is.
pub fn compass_drum(w: i32) -> impl Iterator<Item = (i32, i32, f32)> {
    let r = w as f32 * 0.5 * 1.06;
    (0..w).map(move |x| {
        let t = ((x as f32 + 0.5 - w as f32 * 0.5) / r).clamp(-1.0, 1.0);
        let a = t.asin();
        (x, (a * r).round() as i32, a.cos().powf(0.55))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_square_is_drawn_where_it_stands() {
        let q = |x: f32, y: f32| Vec3::new(x, y, 0.0);
        let t = |p| Tri { p, n: [Vec3::Z; 3], uv: [Vec2::ZERO; 3], skin: None, part: 1 };
        let tris = [t([q(-1.0, -1.0), q(1.0, -1.0), q(1.0, 1.0)]), t([q(-1.0, -1.0), q(1.0, 1.0), q(-1.0, 1.0)])];
        let mut parts = [Vec3::ZERO; 6];
        parts[1] = Vec3::new(0.0, 1.0, 0.0);
        let p = render(&tris, Mat3::IDENTITY, 5.0, Vec3::ZERO, Vec2::new(10.0, 8.0), 20, 16, &Light::Glow(parts));
        let at = |x: usize, y: usize| p.px[y * p.w + x];
        assert!(at(10, 8)[3] == 1.0 && at(10, 8)[1] > 0.5 && at(10, 8)[0] < 0.2);
        assert!(at(5, 3)[3] == 1.0 && at(14, 12)[3] == 1.0);
        assert!(at(3, 8)[3] == 0.0 && at(10, 14)[3] == 0.0);
    }

    #[test]
    fn the_drum_is_straight_ahead_in_the_middle() {
        let d: Vec<_> = compass_drum(55).collect();
        assert_eq!(d[27].1, 0);
        assert!(d[27].2 > 0.99 && d[0].2 < 0.7);
        assert!(d.windows(2).all(|w| w[1].1 >= w[0].1));
        assert!((d[54].1 + d[0].1).abs() <= 1 && d[54].1 > 30);
    }
}
