//! Accessibility: People Markers and Item Markers (settings PeopleMarkers, ItemMarkers; off by default).
//!
//! A small shape over everyone in sight - a diamond for people who'd attack you, a ring for everyone else - and a
//! pointer over things lying about to pick up nearby, for eyes that lose them in the dark or against a busy wall.
//! Shape says it without colour; the colours follow Color-Blind Mode. Only what can be seen is marked, and not other
//! players in a match against them.

use crate::ai::{Npc, NpcState};
use crate::alertui::{hd_icon, seg};
use crate::pickups::PickupItem;
use crate::{FlyCam, LevelRes};
use bevy::prelude::*;
use glam::DVec3;
use std::collections::HashMap;

/// How far people and items are marked (Unreal units).
const PEOPLE: f64 = 3000.0;
const ITEMS: f64 = 1000.0;
/// Seconds between looks at whether something can be seen.
const LOOK: f32 = 0.25;

#[derive(Component)]
pub struct SightMark;

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Foe,
    Other,
    Item,
}

#[derive(Default)]
pub struct Marks {
    icons: Vec<Handle<Image>>,
    /// Drawn for this Color-Blind Mode.
    blind: Option<bool>,
    /// Marker nodes, handed out again every frame.
    nodes: Vec<Entity>,
    /// (seconds to the next look, seen).
    seen: HashMap<Entity, (f32, bool)>,
}

fn bytes(c: [f32; 3]) -> [f32; 3] {
    c.map(|v| v * 255.0)
}

fn diamond(c: [f32; 3]) -> Image {
    hd_icon(|p| {
        let q = (p - Vec2::splat(8.0)).abs();
        (((q.x + q.y) - 6.2) * std::f32::consts::FRAC_1_SQRT_2, c)
    })
}

fn ring(c: [f32; 3]) -> Image {
    hd_icon(|p| ((p.distance(Vec2::splat(8.0)) - 4.4).abs() - 1.2, c))
}

/// A chevron pointing down at the thing.
fn pointer(c: [f32; 3]) -> Image {
    hd_icon(|p| {
        let tip = Vec2::new(8.0, 12.0);
        (seg(p, Vec2::new(3.6, 6.6), tip).min(seg(p, Vec2::new(12.4, 6.6), tip)) - 1.2, c)
    })
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn sight_marks_system(
    mut commands: Commands,
    time: Res<Time<Real>>,
    level: Res<LevelRes>,
    blockers: Res<crate::actors::Blockers>,
    people: Query<(Entity, &Npc)>,
    items: Query<(Entity, &PickupItem, Option<&crate::actors::Deco>, Option<&crate::destruct::Loose>, Option<&Visibility>), Without<SightMark>>,
    cam: Query<(&Camera, &GlobalTransform), With<FlyCam>>,
    window: Single<&Window>,
    mut images: ResMut<Assets<Image>>,
    mut nodes: Query<(&mut Node, &mut Visibility, &mut ImageNode), With<SightMark>>,
    mut st: Local<Marks>,
) {
    let _prof = crate::prof::scope("sightmarks::sight_marks_system");
    let (want_people, want_items) = (setting!("PeopleMarkers") > 0.5 && !crate::deathmatch::versus(), setting!("ItemMarkers") > 0.5);
    let on = (want_people || want_items)
        && !crate::consys::third_person()
        && !crate::cinematic::active()
        && !crate::menus::open()
        && !crate::computers::open()
        && !crate::inventory_screen::screen_open()
        && !crate::menus::intro_map();
    if !on && st.nodes.is_empty() {
        return;
    }
    let st = &mut *st;
    let mut marks: Vec<(Vec2, Kind)> = Vec::new();
    if let (true, Ok((camera, cam_gt))) = (on, cam.single()) {
        let e = dx_level::bevy_to_ue(cam_gt.translation().to_array());
        let eye = DVec3::new(e[0] as f64, e[1] as f64, e[2] as f64);
        let lvl = &level.0;
        let dt = time.delta_secs();
        let mut alive: HashMap<Entity, (f32, bool)> = HashMap::with_capacity(st.seen.len());
        let mut mark = |who: Entity, at: DVec3, far: f64, kind: Kind| {
            if at.distance(eye) > far {
                return;
            }
            let p = Vec3::from(dx_level::ue_to_bevy(at.as_vec3().to_array()));
            let Ok(v) = camera.world_to_viewport(cam_gt, p) else { return };
            // (Looks are spread out: not everyone in the same frame.)
            let (mut t, mut seen) = st.seen.get(&who).copied().unwrap_or((0.0, false));
            t -= dt;
            if t <= 0.0 {
                t = LOOK * (1.0 + (who.index_u32() % 4) as f32 * 0.1);
                seen = lvl.collision.trace(eye, at, DVec3::ZERO).fraction >= 0.999;
            }
            alive.insert(who, (t, seen));
            if seen {
                marks.push((v, kind));
            }
        };
        if want_people {
            for (e, n) in &people {
                let Some(c) = blockers.list.get(n.blocker).filter(|c| c.radius > 0.0) else { continue };
                if n.state == NpcState::Dead {
                    continue;
                }
                let kind = if n.hates("Player") { Kind::Foe } else { Kind::Other };
                mark(e, c.center + DVec3::Z * (c.height + 8.0), PEOPLE, kind);
            }
        }
        if want_items {
            for (e, it, deco, loose, vis) in &items {
                if vis == Some(&Visibility::Hidden) {
                    continue;
                }
                let at = match (deco, loose, it.actor) {
                    (Some(d), _, _) => d.body.location,
                    (_, Some(l), _) => l.pos,
                    (_, _, Some(a)) => {
                        let l = lvl.actors[a].location();
                        DVec3::new(l[0] as f64, l[1] as f64, l[2] as f64)
                    }
                    _ => continue,
                };
                mark(e, at + DVec3::Z * 12.0, ITEMS, Kind::Item);
            }
        }
        st.seen = alive;
    }
    let blind = crate::access::color_blind() > 0;
    let redrawn = st.blind != Some(blind);
    if redrawn {
        st.blind = Some(blind);
        st.icons = [
            diamond(bytes(crate::access::hostile())),
            ring(bytes(crate::access::friendly())),
            pointer([255.0, 225.0, 60.0]),
        ]
        .into_iter()
        .map(|i| images.add(i))
        .collect();
    }
    while st.nodes.len() < marks.len() {
        let id = commands
            .spawn((
                SightMark,
                ImageNode::new(st.icons[0].clone()),
                Node { position_type: PositionType::Absolute, ..default() },
                Visibility::Hidden,
                GlobalZIndex(7),
            ))
            .id();
        st.nodes.push(id);
    }
    let unit = crate::hud::ui_scale(&window) / window.scale_factor();
    // (Nodes gone with their map are made again.)
    let mut lost = Vec::new();
    for (i, id) in st.nodes.iter().enumerate() {
        let Ok((mut node, mut vis, mut img)) = nodes.get_mut(*id) else {
            if commands.get_entity(*id).is_err() {
                lost.push(*id);
            }
            continue;
        };
        let Some((v, kind)) = marks.get(i) else {
            vis.set_if_neq(Visibility::Hidden);
            continue;
        };
        let step = if *kind == Kind::Item { setting!("ItemMarkers") } else { setting!("PeopleMarkers") };
        let size = if step > 1.5 { 28.0 } else { 17.0 } * unit;
        crate::uinode::set_rect(&mut node, (v.x - size * 0.5).round(), (v.y - size).round(), size, size);
        let icon = &st.icons[*kind as usize];
        if img.image != *icon {
            img.image = icon.clone();
        }
        vis.set_if_neq(Visibility::Inherited);
    }
    st.nodes.retain(|n| !lost.contains(n));
}
