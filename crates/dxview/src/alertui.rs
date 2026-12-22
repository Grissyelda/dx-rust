//! Enhancement: alert indicators (setting AlertIndicators, AI group, off by default).
//!
//! A small marker over the head of a guard hostile to the player, while it can be seen: an eye filling up as
//! the guard grows suspicious (its readiness to attack), a question mark while it searches, an exclamation mark
//! in a fight. Our own art in the original HUD's manner - thin outlined glyphs in the HUD theme's text colour,
//! amber for searching, red for a fight - drawn once per theme (as smooth shapes with HD Interface).

use crate::ai::{Npc, NpcState, Target};
use crate::{FlyCam, LevelRes};
use bevy::asset::RenderAssetUsages;
use bevy::image::{ImageSampler, ImageSamplerDescriptor};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use glam::DVec3;
use std::collections::HashMap;

/// Icon size in pixels (drawn at 1x; shown at the HUD's scale).
const S: usize = 16;
/// Gauge steps (0..=GAUGE) + question + exclamation.
const GAUGE: usize = 8;
const QUESTION: usize = GAUGE + 1;
const BANG: usize = GAUGE + 2;

#[derive(Component)]
pub struct AlertMark;

#[derive(Default)]
pub struct AlertUi {
    icons: Vec<Handle<Image>>,
    theme: [u8; 3],
    /// The icons are the HD Interface ones.
    hd: bool,
    /// Pawn entity -> (marker node, icon shown).
    marks: HashMap<Entity, (Entity, usize)>,
    /// Pawn entity -> (seconds to the next line-of-sight check, last answer).
    los: HashMap<Entity, (f32, bool)>,
    /// Eased fill of each pawn's gauge (so it doesn't flicker as readiness ticks).
    fill: HashMap<Entity, f32>,
}

fn put(px: &mut [[u8; 4]], x: i32, y: i32, c: [u8; 4]) {
    if x >= 0 && y >= 0 && (x as usize) < S && (y as usize) < S {
        px[y as usize * S + x as usize] = c;
    }
}

/// Paints `mask` (1 = colour) with a one-pixel dark outline around it.
fn stamp(px: &mut [[u8; 4]], mask: &[[bool; S]; S], col: [u8; 4]) {
    for y in 0..S as i32 {
        for x in 0..S as i32 {
            if mask[y as usize][x as usize] {
                continue;
            }
            let near = (-1..=1).any(|dy| {
                (-1..=1).any(|dx| {
                    let (u, v) = (x + dx, y + dy);
                    u >= 0 && v >= 0 && (u as usize) < S && (v as usize) < S && mask[v as usize][u as usize]
                })
            });
            if near {
                put(px, x, y, [0, 0, 0, 200]);
            }
        }
    }
    for y in 0..S {
        for x in 0..S {
            if mask[y][x] {
                px[y * S + x] = col;
            }
        }
    }
}

/// The eye: a lens outline 14 wide, 8 high, with a pupil; `fill` 0..1 floods it from the bottom.
fn eye(level: f32, col: [u8; 3]) -> Vec<[u8; 4]> {
    let mut px = vec![[0u8; 4]; S * S];
    let (cx, cy) = (7.5f32, 7.5f32);
    let mut outline = [[false; S]; S];
    let mut inside = [[false; S]; S];
    for y in 0..S {
        for x in 0..S {
            let (dx, dy) = ((x as f32 + 0.5 - cx) / 7.0, (y as f32 + 0.5 - cy) / 4.2);
            // Lens: two arcs meeting at the corners.
            let lens = dy.abs() <= (1.0 - dx * dx).max(0.0);
            let inner = (dy.abs() * 4.2 + 1.0) / 4.2 <= (1.0 - (dx * 7.0 / 5.8).powi(2)).max(0.0);
            if lens && !inner {
                outline[y][x] = true;
            } else if inner {
                inside[y][x] = true;
            }
        }
    }
    // Fill rising from the bottom of the lens (the pupil always shows).
    let top = cy + 4.2 - level * 8.4;
    let warm = [
        (col[0] as f32 + (255.0 - col[0] as f32) * level) as u8,
        (col[1] as f32 * (1.0 - level * 0.35)) as u8,
        (col[2] as f32 * (1.0 - level)) as u8,
    ];
    let mut fillm = [[false; S]; S];
    for y in 0..S {
        for x in 0..S {
            let pupil = ((x as f32 + 0.5 - cx).powi(2) + (y as f32 + 0.5 - cy).powi(2)).sqrt() <= 1.6;
            if inside[y][x] && (y as f32 + 0.5 >= top || pupil) {
                fillm[y][x] = true;
            }
        }
    }
    stamp(&mut px, &outline, [col[0], col[1], col[2], 255]);
    for y in 0..S {
        for x in 0..S {
            if fillm[y][x] {
                px[y * S + x] = [warm[0], warm[1], warm[2], 230];
            }
        }
    }
    px
}

/// 5 x 9 glyphs (? and !), stretched to 10 x 14 pixels.
const Q: [&str; 9] = [".###.", "#...#", "....#", "...#.", "..#..", "..#..", ".....", "..#..", "..#.."];
const B: [&str; 9] = ["..#..", "..#..", "..#..", "..#..", "..#..", "..#..", ".....", "..#..", "..#.."];

fn glyph(rows: &[&str; 9], col: [u8; 3]) -> Vec<[u8; 4]> {
    let mut px = vec![[0u8; 4]; S * S];
    let mut m = [[false; S]; S];
    for y in 0..14 {
        let row = rows[y * 9 / 14].as_bytes();
        for x in 0..10 {
            if row[x / 2] == b'#' {
                m[1 + y][3 + x] = true;
            }
        }
    }
    stamp(&mut px, &m, [col[0], col[1], col[2], 255]);
    px
}

/// The exclamation mark as an image (living.rs alarm pings).
pub(crate) fn bang_icon(col: [u8; 3]) -> Image {
    if crate::uicanvas::hd_on() { hd_bang(col) } else { image(glyph(&B, col)) }
}

/// HD Interface: the same icons as smooth shapes, 64 pixels square.
const HS: usize = 64;

/// Distance (icon units, 0..16) to the segment a-b.
fn seg(p: Vec2, a: Vec2, b: Vec2) -> f32 {
    let t = ((p - a).dot(b - a) / (b - a).length_squared().max(1e-6)).clamp(0.0, 1.0);
    p.distance(a + (b - a) * t)
}

/// Paints an HD icon: `shape(p)` = (distance to the shape, its colour); a soft dark rim goes round it.
fn hd_icon(shape: impl Fn(Vec2) -> (f32, [f32; 3])) -> Image {
    let unit = S as f32 / HS as f32;
    let px: Vec<[u8; 4]> = (0..HS * HS)
        .map(|i| {
            let p = (Vec2::new((i % HS) as f32, (i / HS) as f32) + 0.5) * unit;
            let (d, c) = shape(p);
            let ink = (0.5 - d / unit).clamp(0.0, 1.0);
            let rim = (1.0 - d.max(0.0) / 1.1).clamp(0.0, 1.0) * 0.8;
            let a = ink + (1.0 - ink) * rim;
            let k = if a > 0.0 { ink / a } else { 0.0 };
            [(c[0] * k) as u8, (c[1] * k) as u8, (c[2] * k) as u8, (a * 255.0) as u8]
        })
        .collect();
    let mut img = Image::new(
        Extent3d { width: HS as u32, height: HS as u32, depth_or_array_layers: 1 },
        TextureDimension::D2,
        px.into_iter().flatten().collect(),
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    );
    img.sampler = ImageSampler::linear();
    img
}

fn hd_eye(level: f32, col: [u8; 3]) -> Image {
    let c = col.map(f32::from);
    let warm = [c[0] + (255.0 - c[0]) * level, c[1] * (1.0 - level * 0.35), c[2] * (1.0 - level)];
    // The lens is where two circles meet: 14 wide, 8 high.
    let (hw, hh) = (6.8f32, 3.9f32);
    let r = (hw * hw + hh * hh) / (2.0 * hh);
    let mid = Vec2::new(8.0, 8.0);
    let top = mid.y + hh - level * hh * 2.0;
    hd_icon(|p| {
        let q = p - mid;
        let lens = (q.distance(Vec2::new(0.0, r - hh)) - r).max(q.distance(Vec2::new(0.0, hh - r)) - r);
        let line = (lens + 0.45).abs() - 0.45;
        let pupil = q.length() - 1.55;
        let fill = (lens + 1.3).max(top - p.y);
        let inner = pupil.min(fill);
        if line <= inner { (line, c) } else { (inner, warm) }
    })
}

fn hd_question(col: [u8; 3]) -> Image {
    let c = col.map(f32::from);
    // The hook: an arc from the left over the top to the lower right, then down to the stem.
    let mid = Vec2::new(8.0, 5.4);
    let mut pts: Vec<Vec2> = (0..=20)
        .map(|i| {
            let a = (-180.0 + 225.0 * i as f32 / 20.0f32).to_radians();
            mid + Vec2::new(a.cos(), a.sin()) * 3.2
        })
        .collect();
    pts.push(Vec2::new(8.3, 8.9));
    pts.push(Vec2::new(8.0, 10.4));
    hd_icon(|p| {
        let hook = pts.windows(2).map(|w| seg(p, w[0], w[1])).fold(f32::MAX, f32::min) - 0.95;
        (hook.min(p.distance(Vec2::new(8.0, 13.6)) - 1.2), c)
    })
}

fn hd_bang(col: [u8; 3]) -> Image {
    let c = col.map(f32::from);
    hd_icon(|p| {
        // Wider at the top.
        let t = ((p.y - 2.4) / 7.8).clamp(0.0, 1.0);
        let stem = seg(p, Vec2::new(8.0, 2.8), Vec2::new(8.0, 10.2)) - (1.35 - 0.55 * t);
        (stem.min(p.distance(Vec2::new(8.0, 13.6)) - 1.25), c)
    })
}

fn image(px: Vec<[u8; 4]>) -> Image {
    let mut img = Image::new(
        Extent3d { width: S as u32, height: S as u32, depth_or_array_layers: 1 },
        TextureDimension::D2,
        px.into_iter().flatten().collect(),
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    );
    img.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor::nearest());
    img
}

#[allow(clippy::too_many_arguments)]
pub fn alert_ui_system(
    mut commands: Commands,
    time: Res<Time>,
    level: Res<LevelRes>,
    npcs: Query<(Entity, &Npc)>,
    blockers: Res<crate::actors::Blockers>,
    cam: Query<(&Camera, &GlobalTransform), With<FlyCam>>,
    window: Single<&Window>,
    mut images: ResMut<Assets<Image>>,
    mut st: Local<AlertUi>,
    mut nodes: Query<(&mut Node, &mut Visibility, &mut ImageNode), With<AlertMark>>,
) {
    let _prof = crate::prof::scope("alertui::alert_ui_system");
    let on = crate::smartai::indicators()
        && !crate::consys::third_person()
        && !crate::menus::open()
        && !crate::computers::open()
        && !crate::inventory_screen::screen_open();
    // Off with nothing marked (the common case): nothing to do.
    if !on && st.marks.is_empty() {
        return;
    }
    // Pawns gone (or a new map): drop their markers.
    let alive: std::collections::HashSet<Entity> = npcs.iter().map(|(e, _)| e).collect();
    let gone: Vec<Entity> = st.marks.keys().filter(|e| !alive.contains(e)).copied().collect();
    for e in gone {
        if let Some((m, _)) = st.marks.remove(&e) {
            commands.entity(m).despawn();
        }
        st.los.remove(&e);
        st.fill.remove(&e);
    }
    let theme = crate::menuui::h_col(9);
    let hd = crate::uicanvas::hd_on();
    if st.icons.is_empty() || st.theme != theme || st.hd != hd {
        st.theme = theme;
        st.hd = hd;
        let amber = [255, 196, 64];
        let red = [255, 60, 48];
        st.icons = (0..=GAUGE)
            .map(|k| k as f32 / GAUGE as f32)
            .map(|f| if hd { hd_eye(f, theme) } else { image(eye(f, theme)) })
            .chain([
                if hd { hd_question(amber) } else { image(glyph(&Q, amber)) },
                if hd { hd_bang(red) } else { image(glyph(&B, red)) },
            ])
            .map(|i| images.add(i))
            .collect();
        for (_, shown) in st.marks.values_mut() {
            *shown = usize::MAX;
        }
    }
    let Ok((camera, cam_gt)) = cam.single() else { return };
    let eye_ue = {
        let e = dx_level::bevy_to_ue(cam_gt.translation().to_array());
        DVec3::new(e[0] as f64, e[1] as f64, e[2] as f64)
    };
    let scale = crate::hud::ui_scale(&window) / window.scale_factor();
    let size = S as f32 * scale;
    let dt = time.delta_secs();
    let lvl = &level.0;
    for (e, npc) in &npcs {
        let c = blockers.list.get(npc.blocker).copied();
        let mut want: Option<usize> = None;
        if on && npc.state != NpcState::Dead && npc.hates("Player") {
            if let Some(c) = c.filter(|c| c.radius > 0.0) {
                let fill = st.fill.entry(e).or_insert(0.0);
                *fill += (npc.readiness.clamp(0.0, 1.0) - *fill) * (dt * 8.0).min(1.0);
                let fill = *fill;
                want = if matches!(npc.state, NpcState::Attacking | NpcState::Surprised(_) | NpcState::Alerting)
                    && npc.target == Some(Target::Player)
                {
                    Some(BANG)
                } else if npc.state == NpcState::Seeking {
                    Some(QUESTION)
                } else if fill > 0.04 {
                    Some(((fill * GAUGE as f32).ceil() as usize).clamp(1, GAUGE))
                } else {
                    None
                };
                let head = c.center + DVec3::new(0.0, 0.0, c.height + 16.0);
                if want.is_some() && head.distance(eye_ue) > 3000.0 {
                    want = None;
                }
                if want.is_some() {
                    // In sight (checked a few times a second).
                    let (t, seen) = st.los.entry(e).or_insert((0.0, false));
                    *t -= dt;
                    if *t <= 0.0 {
                        *t = 0.2;
                        *seen = lvl.collision.trace(eye_ue, head, DVec3::ZERO).fraction >= 0.999;
                    }
                    if !*seen {
                        want = None;
                    }
                }
                if let Some(k) = want {
                    let p = Vec3::from(dx_level::ue_to_bevy(head.as_vec3().to_array()));
                    match camera.world_to_viewport(cam_gt, p) {
                        Ok(v) => {
                            let icons = st.icons.clone();
                            let (m, shown) = *st.marks.entry(e).or_insert_with(|| {
                                let m = commands
                                    .spawn((
                                        AlertMark,
                                        ImageNode::new(icons[k].clone()),
                                        Node { position_type: PositionType::Absolute, ..default() },
                                        Visibility::Hidden,
                                        GlobalZIndex(8),
                                        Pickable::IGNORE,
                                    ))
                                    .id();
                                (m, usize::MAX)
                            });
                            if let Ok((mut n, mut vis, mut img)) = nodes.get_mut(m) {
                                n.left = Val::Px((v.x - size * 0.5).round());
                                n.top = Val::Px((v.y - size).round());
                                n.width = Val::Px(size);
                                n.height = Val::Px(size);
                                vis.set_if_neq(Visibility::Inherited);
                                if shown != k {
                                    img.image = icons[k].clone();
                                }
                            }
                            if let Some(entry) = st.marks.get_mut(&e) {
                                entry.1 = k;
                            }
                        }
                        Err(_) => want = None,
                    }
                }
            }
        }
        if want.is_none() {
            if let Some((m, _)) = st.marks.get(&e) {
                if let Ok((_, mut vis, _)) = nodes.get_mut(*m) {
                    vis.set_if_neq(Visibility::Hidden);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ALERT_ICONS=<out.ppm> writes the HD icons side by side.
    #[test]
    fn hd_icons_have_ink_and_clear_corners() {
        let all = [hd_eye(0.0, [200, 200, 200]), hd_eye(0.5, [200, 200, 200]), hd_eye(1.0, [200, 200, 200]), hd_question([255, 196, 64]), hd_bang([255, 60, 48])];
        for i in &all {
            let d = i.data.as_ref().unwrap();
            assert_eq!(d[3], 0);
            assert!(d.chunks(4).any(|p| p[3] == 255 && p[0] > 190));
        }
        if let Ok(out) = std::env::var("ALERT_ICONS") {
            let mut ppm = format!("P6 {} {HS} 255\n", HS * all.len()).into_bytes();
            for y in 0..HS {
                for i in &all {
                    for p in i.data.as_ref().unwrap()[y * HS * 4..(y + 1) * HS * 4].chunks(4) {
                        let a = p[3] as u32;
                        ppm.extend([0, 1, 2].map(|k| ((p[k] as u32 * a + 90 * (255 - a)) / 255) as u8));
                    }
                }
            }
            std::fs::write(out, ppm).unwrap();
        }
    }
}
