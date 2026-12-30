//! 3D Screens (setting Screens3D, ours): on the Health and Augmentations screens the player himself stands where the
//! original's flat figure is, as he is on the medkit's (holo.rs). The screens' own frames, lines and labels are drawn in
//! front of him; on the Health screen he wears his health and his wounds, on the other his augmentations light up in him
//! where they are, gold at rest and green at work.

use crate::classic_hud::HudLayer;
use crate::holo::{Glow, Holo, HoloParams, Vitals};
use crate::inventory_screen::{blank, upload};
use crate::uicanvas::Canvas;
use bevy::prelude::*;
use std::sync::Mutex;

pub fn on() -> bool {
    setting!("Screens3D") > 0.5
}

/// The figure's place on the 640 x 480 screen, from the middle of the original's (its height kept).
pub const SIZE: (i32, i32) = (277, 388);

/// An augmentation he has: its body location (AugmentationManager's order), at work, and picked in the list.
#[derive(Clone, Copy, Debug)]
pub struct Aug {
    pub location: u8,
    pub active: bool,
    pub picked: bool,
}

/// What the screen shows of him this frame.
#[derive(Clone)]
pub enum Show {
    /// The part under the cursor or picked (persona's order).
    Health(Option<usize>),
    Augs(Vec<Aug>),
}

pub struct Wanted {
    /// His place on the canvas (x, y), what to show, and what is drawn in front.
    pub at: (i32, i32),
    pub show: Show,
    pub front: Canvas,
}

pub struct Request {
    pub want: Wanted,
    /// The canvas's origin and scale on the window, the window's scale factor, the cursor on the canvas.
    pub ox: i32,
    pub oy: i32,
    pub d: f32,
    pub sf: f32,
    pub mouse: (i32, i32),
}

static REQ: Mutex<Option<Request>> = Mutex::new(None);

pub fn request(r: Option<Request>) {
    if let Ok(mut g) = REQ.lock() {
        *g = r;
    }
}

#[derive(Component)]
pub struct FigureNode;

#[derive(Default)]
pub struct State {
    holo: Option<Holo>,
    /// The figure's node; the front's image, node, last pixels and layer.
    body: Option<Entity>,
    front: Option<(Handle<Image>, Entity, Vec<u8>, Handle<HudLayer>)>,
    vitals: Vitals,
    /// Seconds since it opened, on which of the two screens.
    up: f32,
    open: Option<bool>,
    hot: f32,
}

/// Where the lights of a location are: (bone, off it, radius).
const PLACES: [&[(&str, Vec3, f32)]; 6] = [
    &[("DEF-spine.006", Vec3::new(0.0, 0.13, 0.01), 0.060)],
    &[("DEF-spine.006", Vec3::new(0.034, 0.075, 0.09), 0.018), ("DEF-spine.006", Vec3::new(-0.034, 0.075, 0.09), 0.018)],
    &[("DEF-spine.003", Vec3::new(0.0, 0.05, 0.03), 0.085)],
    &[("DEF-forearm.L", Vec3::ZERO, 0.055), ("DEF-forearm.R", Vec3::ZERO, 0.055)],
    &[("DEF-shin.L", Vec3::ZERO, 0.070), ("DEF-shin.R", Vec3::ZERO, 0.070)],
    // (Subdermal: scales all over instead.)
    &[],
];

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn figure_view_system(
    mut commands: Commands,
    time: Res<Time<Real>>,
    mut st: Local<State>,
    (mut images, mut layers): (ResMut<Assets<Image>>, ResMut<Assets<HudLayer>>),
    (mut meshes, mut holos, mut cams): (ResMut<Assets<Mesh>>, ResMut<Assets<crate::holo::HoloMaterial>>, Query<&mut Camera>),
    mut assets: ResMut<crate::weapons::RuntimeAssets>,
    ph: Res<crate::ai::PlayerHealth>,
    mut nodes: Query<(&mut Node, &mut Visibility), With<FigureNode>>,
) {
    let st = &mut *st;
    let Some(req) = REQ.lock().ok().and_then(|mut r| r.take()) else {
        if st.open.take().is_some() {
            if let Some(h) = &st.holo {
                h.show(&mut cams, false);
            }
            for (_, mut v) in &mut nodes {
                v.set_if_neq(Visibility::Hidden);
            }
        }
        return;
    };
    let dt = time.delta_secs().min(0.1);
    let augs = matches!(req.want.show, Show::Augs(_));
    let health: [f32; 6] = std::array::from_fn(|i| (ph.parts[crate::persona::PARTS[i]] / 100.0).clamp(0.0, 1.0));
    if st.open != Some(augs) {
        st.open = Some(augs);
        st.up = 0.0;
        st.vitals = Vitals::new(health);
        if st.holo.as_ref().is_some_and(|h| h.who != crate::holo::who()) {
            st.holo.take().unwrap().remove(&mut commands);
            if let Some(e) = st.body.take() {
                commands.entity(e).try_despawn();
            }
        }
        if st.holo.is_none() {
            st.holo = Holo::new(1, &mut commands, &mut images, &mut meshes, &mut holos, &mut assets);
        }
    }
    let Some(h) = &mut st.holo else { return };
    if st.body.is_none() {
        let l = layers.add(HudLayer::new(h.image.clone()));
        st.body = Some(commands.spawn((FigureNode, crate::loader::Persist, MaterialNode(l), Node { position_type: PositionType::Absolute, ..default() }, Visibility::Hidden, GlobalZIndex(41))).id());
    }
    if st.front.is_none() {
        let im = images.add(blank(1, 1));
        let l = layers.add(HudLayer::new(im.clone()));
        let e = commands.spawn((FigureNode, crate::loader::Persist, MaterialNode(l.clone()), Node { position_type: PositionType::Absolute, ..default() }, Visibility::Hidden, GlobalZIndex(42))).id();
        st.front = Some((im, e, Vec::new(), l));
    }
    st.up += dt;
    st.vitals.step(dt, &health, if augs { Vec3::ZERO } else { crate::holo::ails(&ph) });
    // He turns a little toward the cursor, and sways on his own.
    let (x, y) = req.want.at;
    let off = ((req.mouse.0 - x) as f32 / SIZE.0 as f32 - 0.5).clamp(-0.7, 1.6);
    let want = off * 0.55 + 0.09 * (st.up * 0.7).sin();
    h.yaw += (want - h.yaw) * (1.0 - (-dt * 4.0).exp());
    let mut p = HoloParams::default();
    let mut glows: Vec<Glow> = Vec::new();
    let mut marks = Vec::new();
    st.vitals.fill(&mut p);
    let mut part = -1.0;
    match &req.want.show {
        Show::Health(sel) => {
            marks = crate::marks::left(&ph);
            part = sel.map_or(-1.0, |i| i as f32);
        }
        Show::Augs(list) => {
            // (DXVIEW_AUGSHOW=1: one of each, for screenshots.)
            let all: Vec<Aug> = (0..6).map(|i| Aug { location: i, active: i % 2 == 0, picked: i == 3 }).collect();
            let list = if env_on!("DXVIEW_AUGSHOW") { &all } else { list };
            // A cool body, so what is built into it stands out.
            for q in &mut p.part {
                *q = Vec4::new(0.12, 0.25, 0.42, 2.0);
            }
            p.state.w *= 0.5;
            for loc in 0..6u8 {
                let here = || list.iter().filter(|a| a.location == loc);
                if here().next().is_none() {
                    continue;
                }
                let (active, picked) = (here().any(|a| a.active), here().any(|a| a.picked));
                let beat = 0.5 + 0.5 * (st.up * if active { 5.0 } else { 2.0 } + loc as f32 * 1.3).sin();
                let c = if active { Vec3::new(0.10, 1.0, 0.25) * (0.75 + 0.45 * beat) } else { Vec3::new(1.0, 0.66, 0.10) * (0.42 + 0.10 * beat) };
                let c = c * if picked { 1.5 } else { 1.0 };
                if loc == 5 {
                    p.kind.y = if active { 1.0 } else if picked { 0.70 } else { 0.5 };
                }
                for (bone, off, r) in PLACES[loc as usize] {
                    glows.push(Glow { bone, off: *off, radius: r * if picked { 1.12 } else { 1.0 }, colour: c });
                }
            }
        }
    }
    st.hot = if part >= 0.0 { (st.hot + dt / 0.12).min(1.0) } else { 0.0 };
    p.now = Vec4::new(st.up, part, st.up / 0.40 * 2.1, st.hot * 0.6);
    h.draw(&mut commands, &mut meshes, &mut holos, p, &marks, &glows);
    h.show(&mut cams, true);
    let mut place = |e: Entity, x: i32, y: i32, w: i32, hh: i32| {
        if let Ok((mut n, mut v)) = nodes.get_mut(e) {
            let at = |o: i32, k: i32| (o as f32 + k as f32 * req.d) / req.sf;
            crate::uinode::set_rect(&mut n, at(req.ox, x), at(req.oy, y), w as f32 * req.d / req.sf, hh as f32 * req.d / req.sf);
            v.set_if_neq(Visibility::Inherited);
        }
    };
    if let Some(e) = st.body {
        place(e, x, y, SIZE.0, SIZE.1);
    }
    if let Some((im, e, last, layer)) = &mut st.front {
        let c = &req.want.front;
        crate::hud::set_filter(&mut images, im, c.s, req.d);
        if upload(&mut images, im, last, c) {
            // (A picture of a new size: the layer looks at it again.)
            if let Some(m) = layers.get_mut(&*layer) {
                m.into_inner();
            }
        }
        place(*e, 0, 0, c.w, c.h);
    }
}
