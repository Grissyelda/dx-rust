//! Mesh actors in the viewer: spawning, Unreal-style vertex lighting, and decoration physics
//! (falling at level start, pushing, sliding to a stop).

use bevy::{
    asset::RenderAssetUsages,
    mesh::{Indices, PrimitiveTopology},
    prelude::*,
};
use dx_level::actors::{light_part, rotator_to_bevy_mat3, MeshActor};
use dx_level::collision::{trace_cylinder, Cylinder};
use dx_level::{ue_to_bevy, Level, SurfaceClass};
use glam::DVec3;
use imsim_core::body::{push_spin, push_velocity, Body, BodyPhysics};
use imsim_core::movement::{CollisionWorld, Hit};
use std::collections::HashMap;
use unreal_pkg::props::{find, Value};

/// Live blocking cylinders (decorations move, so this is the authority after load).
#[derive(Resource)]
pub struct Blockers {
    pub list: Vec<Cylinder>,
    /// Blocker index -> decoration entity.
    pub deco: HashMap<usize, Entity>,
    /// Blocker index -> mass, for pushable decorations light enough to move.
    pub pushable_mass: HashMap<usize, f64>,
}

/// Level BSP plus live actor cylinders, optionally ignoring one blocker (the mover itself).
pub struct World<'a> {
    pub level: &'a Level,
    pub blockers: &'a [Cylinder],
    pub ignore: Option<usize>,
    /// Masses of pushable blockers (by blocker index), for the player's push-through behavior.
    pub pushable: Option<&'a HashMap<usize, f64>>,
    /// Movers in their current placement.
    pub movers: Option<&'a [crate::movers::MoverRt]>,
}

impl World<'_> {
    /// A line of sight: like `trace`, but it carries on through see-through grates and fences (masked level faces
    /// - vent covers, chain-link): people see through them as you do.
    /// The hit at `fraction` of from..end is a see-through mover (a vent grate: every part masked or translucent).
    fn grate_mover_at(&self, from: DVec3, end: DVec3, extent: DVec3, fraction: f64) -> bool {
        let Some(rts) = self.movers else { return false };
        self.level.movers.iter().zip(rts).any(|(info, rt)| {
            !info.parts.is_empty()
                && info.parts.iter().all(|p| p.class != dx_level::SurfaceClass::Opaque)
                && crate::movers::trace_mover(info, rt, from, end, extent).is_some_and(|hm| (hm.fraction - fraction).abs() < 1e-4)
        })
    }

    // native: Actor.FastTrace
    pub fn sight(&self, start: DVec3, end: DVec3, extent: DVec3) -> Hit {
        let mut from = start;
        for _ in 0..4 {
            let h = self.trace(from, end, extent);
            if h.fraction >= 1.0 || h.actor.is_some() {
                // Fractions of the whole line.
                let done = (from - start).length() / (end - start).length().max(1e-9);
                return Hit { fraction: done + (1.0 - done) * h.fraction, ..h };
            }
            let at = from + (end - from) * h.fraction;
            if !crate::seethrough::on_grate(self.level, at) && !self.grate_mover_at(from, end, extent, h.fraction) {
                let done = (from - start).length() / (end - start).length().max(1e-9);
                return Hit { fraction: done + (1.0 - done) * h.fraction, ..h };
            }
            from = at + (end - start).normalize_or_zero() * 4.0;
        }
        Hit { fraction: 1.0, normal: DVec3::ZERO, actor: None }
    }
}

impl CollisionWorld for World<'_> {
    // native: Actor.Trace
    // native: Actor.Move
    // native: Actor.SetLocation
    fn trace(&self, start: DVec3, end: DVec3, extent: DVec3) -> Hit {
        let h = self.level.collision.trace(start, end, extent);
        let mut best = Hit {
            fraction: h.fraction,
            normal: h.normal,
            actor: None,
        };
        // The box the swept shape covers up to the nearest hit so far (and a unit past it, for the tenth of a unit a
        // hit backs off): anything wholly outside it can't be hit first (most cylinders and movers on the map, for a
        // short trace or one that meets a wall), so it is skipped before the exact test.
        let seg = end - start;
        let len = seg.length();
        let before_hit = |f: f64| {
            let e = start + seg * (f + 1.0 / len).min(1.0);
            (start.min(e) - extent, start.max(e) + extent)
        };
        let (lo, hi) = before_hit(best.fraction);
        if let Some(rts) = self.movers {
            let ext_len = extent.length();
            let seg_len2 = seg.length_squared();
            for (info, rt) in self.level.movers.iter().zip(rts) {
                // A mover reaches at most info.reach from its Location, however it's turned.
                let reach = info.reach + ext_len;
                let c = rt.location;
                if c.x + reach < lo.x || c.x - reach > hi.x || c.y + reach < lo.y || c.y - reach > hi.y || c.z + reach < lo.z || c.z - reach > hi.z {
                    continue;
                }
                let t = if seg_len2 > 1e-12 { ((c - start).dot(seg) / seg_len2).clamp(0.0, 1.0) } else { 0.0 };
                if (start + seg * t - c).length_squared() > reach * reach {
                    continue;
                }
                if let Some(hm) = crate::movers::trace_mover(info, rt, start, end, extent) {
                    if hm.fraction < best.fraction {
                        best = hm;
                    }
                }
            }
        }
        let (lo, hi) = before_hit(best.fraction);
        for (i, c) in self.blockers.iter().enumerate() {
            // Destroyed decorations and gibbed pawns keep a zero-size cylinder: nothing to hit.
            if Some(i) == self.ignore || c.radius <= 0.0 || c.height <= 0.0 {
                continue;
            }
            if c.center.x + c.radius < lo.x
                || c.center.x - c.radius > hi.x
                || c.center.y + c.radius < lo.y
                || c.center.y - c.radius > hi.y
                || c.center.z + c.height < lo.z
                || c.center.z - c.height > hi.z
            {
                continue;
            }
            // BlockPlayer stops only the player (whose world carries the push masses): shots, projectiles, sight
            // lines and other pawns pass (the training range's booth has one in the line of fire).
            if self.pushable.is_none() && self.level.players_only.contains(&c.actor) {
                continue;
            }
            if let Some(hc) = trace_cylinder(c, start, end, extent) {
                if hc.fraction < best.fraction {
                    best = Hit {
                        fraction: hc.fraction,
                        normal: hc.normal,
                        actor: Some(i),
                    };
                }
            }
        }
        best
    }

    fn pushable_mass(&self, actor: usize) -> Option<f64> {
        self.pushable.and_then(|m| m.get(&actor).copied())
    }
}

/// `World` with a few more cylinders than its blockers (for pawns: the player, the monster-only blocks, what the
/// player carries), swept after them and reported with the indices past the list's end that they would have if
/// appended to it. Pawn movement traces the live blocker list this way instead of copying it for every pawn.
pub struct WorldAnd<'a> {
    pub world: World<'a>,
    pub extra: &'a [Cylinder],
}

impl CollisionWorld for WorldAnd<'_> {
    fn trace(&self, start: DVec3, end: DVec3, extent: DVec3) -> Hit {
        let mut best = self.world.trace(start, end, extent);
        let base = self.world.blockers.len();
        for (j, c) in self.extra.iter().enumerate() {
            if Some(base + j) == self.world.ignore || c.radius <= 0.0 || c.height <= 0.0 {
                continue;
            }
            if self.world.pushable.is_none() && self.world.level.players_only.contains(&c.actor) {
                continue;
            }
            if let Some(hc) = trace_cylinder(c, start, end, extent) {
                if hc.fraction < best.fraction {
                    best = Hit { fraction: hc.fraction, normal: hc.normal, actor: Some(base + j) };
                }
            }
        }
        best
    }

    fn pushable_mass(&self, actor: usize) -> Option<f64> {
        self.world.pushable_mass(actor)
    }

    fn water_at(&self, p: DVec3) -> Option<f64> {
        self.world.water_at(p)
    }
}

/// The player's world: like `World`, plus water zones (only the player swims so far).
pub struct SwimWorld<'a>(pub World<'a>);

impl CollisionWorld for SwimWorld<'_> {
    fn trace(&self, start: DVec3, end: DVec3, extent: DVec3) -> Hit {
        self.0.trace(start, end, extent)
    }
    fn pushable_mass(&self, actor: usize) -> Option<f64> {
        self.0.pushable_mass(actor)
    }
    fn water_at(&self, p: DVec3) -> Option<f64> {
        water_at(self.0.level, p)
    }
    fn zone_velocity(&self, p: DVec3) -> DVec3 {
        crate::zones::velocity(self.0.level, p)
    }
}

/// The fluid friction of the water zone at `p`, if it is one.
pub fn water_at(level: &Level, p: DVec3) -> Option<f64> {
    let z = level.collision.zone_at(p).max(0) as usize;
    // (The Nameless Mod's WaterToggleZone floods and drains its zone.)
    match crate::zones::water_override(level, z) {
        Some(false) => None,
        Some(true) => Some(level.zone_water.get(z).copied().flatten().unwrap_or(1.2) as f64),
        None => level.zone_water.get(z).copied().flatten().map(|f| f as f64),
    }
}

/// Enhancement Smooth Animation (setting SmoothAnimation, ours): longer, eased blends between sequences for the
/// vertex-animated meshes (SMOOTH_TWEEN instead of PlayAnim's 0.1 s TweenTime) and the rebuilt bodies (skeletal
/// fade_len), going back to the idle loop blended too, the view model easing into a new sequence a little longer,
/// and pawns and JC's third-person body turning eased (`smooth_turn_system`, mirror.rs). Gameplay timing stays the
/// original's: a sequence's own clock still waits only the original 0.1 s, so shots and blows land on the same
/// frames, and a sequence restarted (the next shot) keeps the short tween.
pub fn smooth_on() -> bool {
    setting!("SmoothAnimation") > 0.5
}

/// Smooth Animation: seconds a vertex mesh blends into a new sequence (the original's TweenTime is 0.1).
pub const SMOOTH_TWEEN: f32 = 0.25;
/// The original's tween: a new sequence's own clock waits this long (gameplay timing is kept).
const TWEEN_TIME: f32 = 0.1;

/// The plugin for Smooth Animation's turning (added by main.rs).
pub struct SmoothTurnPlugin;

impl Plugin for SmoothTurnPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(PostUpdate, smooth_turn_system.before(bevy::transform::TransformSystems::Propagate));
    }
}

/// Smooth Animation: a pawn's drawn facing eases toward the one the AI gives it (critically damped, ~85 ms) instead
/// of following each step of its turn - and snapping when it's set at once (a new enemy, a conversation). The AI's
/// own yaw (sight cone, aim) is untouched; only the drawn transform lags. ai.rs place_pawn writes the true facing
/// each frame it ticks a pawn; a frame it doesn't, the last one it wrote is still the target.
#[allow(clippy::type_complexity)]
pub fn smooth_turn_system(
    time: Res<Time>,
    mut q: Query<(Entity, &mut Transform, Option<&crate::skeletal::SkelBody>), With<crate::ai::Npc>>,
    mut state: Local<HashMap<Entity, (Quat, Quat)>>,
    mut map_gen: Local<u64>,
) {
    if crate::loader::new_map(&mut map_gen) {
        state.clear();
    }
    if !smooth_on() {
        state.clear();
        return;
    }
    let dt = time.delta_secs().min(0.1);
    let k = 1.0 - (-dt / 0.085).exp();
    for (e, mut tf, skel) in &mut q {
        // (A ragdoll's bones are placed in the world from the body's transform: leave it alone.)
        if skel.is_some_and(|s| s.ragdoll) {
            state.remove(&e);
            continue;
        }
        let now = tf.rotation;
        let (shown, target) = match state.get(&e) {
            // Unchanged since we drew it: the AI didn't write it this frame, the target stands.
            Some(&(shown, target)) if now == shown => (shown, target),
            Some(&(shown, _)) => (shown, now),
            None => (now, now),
        };
        // (A half turn or more at once is a teleport / respawn: no swing.)
        // (Within a hair it lands on the target: a slerp toward it never gets there exactly, and every write marks
        // the pawn and its parts changed.)
        let gap = shown.angle_between(target);
        let next = if gap > 2.6 || gap < 1.0e-3 { target } else { shown.slerp(target, k) };
        if next != now {
            tf.rotation = next;
        }
        state.insert(e, (next, target));
    }
    if state.len() > q.iter().len() + 64 {
        state.retain(|e, _| q.contains(*e));
    }
}

/// Vertex-animated actor (looping its current sequence).
#[derive(Component)]
pub struct Animated {
    pub mesh_actor: usize,
    pub parts: Vec<(Handle<Mesh>, usize)>,
    pub time: f32,
    /// Sequence playing instead of the idle loop (hit reactions, deaths).
    pub clip: Option<crate::weapons::Clip>,
    /// The pose drawn last frame (sequence start, frame count, frame) and the clip clock then, to notice changes.
    pub shown: Option<(usize, usize, f32)>,
    pub shown_t: f32,
    /// Blending from an earlier pose into the new sequence's first frame (UE1 TweenTime): (from pose, elapsed, length).
    // native: Actor.TweenAnim
    pub tween: Option<((usize, usize, f32), f32, f32)>,
    /// Pawn.LipSynch's blend channels (mouth shapes, blinks), layered over the body pose.
    pub face: Face,
    pub face_shown: Option<FaceKey>,
}

/// The face channels as drawn: mouth tween (from frame, to frame, 0..1) and blink frame.
pub type FaceKey = (usize, usize, u16, Option<u16>);

/// Pawn.LipSynch: while the pawn speaks in a conversation its mouth tweens (0.1 s) to the Mouth<phoneme> blend
/// frame of each new phoneme, and closes (MouthClosed) when it stops; in a conversation it blinks, every 2 s with
/// a 40% chance (PlayBlendAnim 'Blink'). Blend frames are the Still pose with only the face changed, so they're
/// layered on the body pose as offsets from Still.
#[derive(Default, Clone)]
pub struct Face {
    /// Phoneme being spoken (b'A', b'E', b'F', b'M', b'O', b'T', b'U', b'X'); None = not speaking.
    pub phoneme: Option<u8>,
    /// In a conversation (LipSynch runs: blinks, gestures).
    pub talking: bool,
    /// LoopBaseConvoAnim's gesture clock (animTimer[2]).
    pub gesture_t: f32,
    mouth: Option<(usize, usize, f32)>,
    /// The mouth tween's length in seconds.
    mouth_len: f32,
    last: Option<u8>,
    was_speaking: bool,
    blink_timer: f32,
    blink: Option<f32>,
}

fn seq_start(mesh: &dx_level::actors::AnimMesh, name: &str) -> Option<(usize, usize, f32)> {
    mesh.seqs.iter().find(|s| s.name.eq_ignore_ascii_case(name)).map(|s| {
        (
            s.start_frame.max(0) as usize,
            s.num_frames.max(1) as usize,
            s.rate,
        )
    })
}

/// Advance LipSynch; returns what to layer this frame (None = nothing).
pub fn update_face(f: &mut Face, mesh: &dx_level::actors::AnimMesh, dt: f32) -> Option<FaceKey> {
    // Enhancement "Smooth Lip Sync" (after Joe Wintergreen's lipsync mod): phonemes blend over 0.16 s instead of
    // snapping in 0.1, the mouth eases shut over 0.25 s, blinks are checked every 0.5 s and play at a fifth of the
    // speed. (Joe's 0.36 s blend never let the mouth reach a shape before the next one came: lips barely parted.)
    let smooth = setting!("SmoothLipSync") > 0.5;
    let (speak_t, close_t, blink_every, blink_rate) = if smooth { (0.16, 0.25, 0.5, 0.2) } else { (0.1, 0.1, 2.0, 1.0) };
    let closed = seq_start(mesh, "MouthClosed").map(|s| s.0);
    let cur = |f: &Face| f.mouth.map(|(a, b, k)| if k >= 0.5 { b } else { a });
    if let Some(p) = f.phoneme {
        f.was_speaking = true;
        if f.last != Some(p) {
            f.last = Some(p);
            let name = match p {
                b'A' => "MouthA",
                b'E' => "MouthE",
                b'F' => "MouthF",
                b'M' => "MouthM",
                b'O' => "MouthO",
                b'T' => "MouthT",
                b'U' => "MouthU",
                _ => "MouthClosed",
            };
            if let Some((to, _, _)) = seq_start(mesh, name) {
                let from = cur(f).or(closed).unwrap_or(to);
                f.mouth = Some((from, to, 0.0));
                f.mouth_len = speak_t;
            }
        }
    } else if f.was_speaking {
        f.was_speaking = false;
        f.last = None;
        if let (Some(c), Some(from)) = (closed, cur(f)) {
            f.mouth = Some((from, c, 0.0));
            f.mouth_len = close_t;
        }
    }
    if let Some(m) = f.mouth.as_mut() {
        m.2 = (m.2 + dt / f.mouth_len.max(0.01)).min(1.0);
        if m.2 >= 1.0 && Some(m.1) == closed && !f.was_speaking {
            f.mouth = None;
        }
    }
    if f.talking && !(crate::overhaul::active() && setting!("their:bEnableBlinking") < 0.5) {
        f.blink_timer += dt;
        if f.blink_timer > blink_every {
            f.blink_timer = 0.0;
            // Helios faces don't blink: the original lids close by stretching the strip of picture over the eye,
            // which on a repainted face is the eye itself (dx_level::actors::LID_FIX).
            if crate::sound::frand() < 0.4 && !dx_level::actors::LID_FIX.load(std::sync::atomic::Ordering::Relaxed) {
                f.blink = Some(0.0);
            }
        }
    } else {
        f.blink_timer = 0.0;
    }
    let mut blink_key = None;
    if let Some(t) = f.blink.as_mut() {
        *t += dt;
        let (_, n, rate) = seq_start(mesh, "Blink").unwrap_or((0, 1, 10.0));
        let fr = *t * rate.max(1.0) * blink_rate;
        if fr >= n as f32 {
            f.blink = None;
        } else {
            blink_key = Some((fr * 64.0) as u16);
        }
    }
    let mouth = f.mouth.map(|(a, b, k)| (a, b, (k * 64.0) as u16));
    match (mouth, blink_key) {
        (None, None) => None,
        (m, b) => {
            let c = closed.unwrap_or(0);
            let (a, bb, k) = m.unwrap_or((c, c, 64));
            Some((a, bb, k, b))
        }
    }
}

/// The face offset for vertex `v` (mesh space), from the drawn [`FaceKey`].
pub fn face_offset(mesh: &dx_level::actors::AnimMesh, key: &FaceKey, still: usize, v: usize) -> [f32; 3] {
    let fv = mesh.frame_verts;
    let at = |fr: usize| mesh.verts.get(fr * fv + v).copied().unwrap_or([0.0; 3]);
    let s = at(still);
    let (a, b, k, blink) = *key;
    let k = k as f32 / 64.0;
    let (pa, pb) = (at(a), at(b));
    let mut o = [0.0f32; 3];
    for i in 0..3 {
        o[i] = (pa[i] + (pb[i] - pa[i]) * k) - s[i];
    }
    if let Some(bf) = blink {
        if let Some((bs, n, _)) = seq_start(mesh, "Blink") {
            let fr = (bf as f32 / 64.0).min(n as f32 - 1.0);
            let p = mesh.sample(bs, n, fr, v);
            for i in 0..3 {
                o[i] += p[i] - s[i];
            }
        }
    }
    o
}

/// Which `Level::mesh_actors` entry an entity draws.
#[derive(Component)]
pub struct MeshActorRef(pub usize);

#[derive(Component)]
pub struct Deco {
    pub body: Body,
    pub blocker: Option<usize>,
    pub mass: f64,
    pub pushable: bool,
    /// Drawing offset (PrePivot) from the collision center, Unreal units.
    pub pre: DVec3,
    pub rotation: [i32; 3],
    pub scale_glow: f32,
    pub parts: Vec<(Handle<Mesh>, usize)>,
    pub mesh_actor: usize,
    pub last_lit: DVec3,
    /// Rotation changed since the transform was last updated.
    pub spun: bool,
    pub name: String,
    pub start: DVec3,
    /// Decoration.Buoyancy: floats in water when greater than Mass.
    pub buoyancy: f64,
    /// DeusExDecoration.bFloating: gently rocking on the water.
    pub floating: bool,
    pub orig_rot: [i32; 3],
    /// Thrown by the player and not yet landed (its landing noise is attributed to the player).
    pub thrown_by_player: bool,
    /// A body thrown from the player's hands (carry.rs corpse drops): thuds and slides when it lands.
    pub thrown_body: bool,
    /// DeusExDecoration.Bump: the PushSound plays while it's shoved and stops 0.2 s after the last push.
    pub push_snd: f32,
    /// Starts in PHYS_Falling (settles under gravity when restored from a save).
    pub falls: bool,
    /// Restored from a save at rest here: its first landing puts it back at exactly this height (the settle
    /// step after a load would otherwise sink it a fraction of a unit each save / load).
    pub rest_z: Option<f64>,
}

/// A PF_Environment mesh part: Unreal maps its texture from the surface normal as seen from the camera (a sphere
/// map), so the metal shines as it turns.
#[derive(Component)]
pub struct EnvMapped;

/// UV_0 = 0.5 + 0.5 * (view-space normal x, -y) for every environment-mapped part, each frame.
pub fn env_map_system(
    cams: Query<&GlobalTransform, (With<crate::FlyCam>, Without<crate::SkyCam>, Without<EnvMapped>)>,
    parts: Query<(Entity, &Mesh3d, &GlobalTransform, &ViewVisibility), With<EnvMapped>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut last: Local<HashMap<Entity, Quat>>,
) {
    let _prof = crate::prof::scope("actors::env_map_system");
    let Some(cam) = cams.iter().next() else { return };
    let cam_t = cam.compute_transform();
    let inv = cam_t.rotation.inverse();
    for (e, m, gt, vis) in &parts {
        // Only what is on screen and near enough for the shine to show (a sphere map follows the view, so every
        // env-mapped bottle and camera on the map was re-uploaded every frame), and only when the view turned.
        let t = gt.compute_transform();
        if !vis.get() || t.translation.distance(cam_t.translation) > 30.0 {
            continue;
        }
        let rot = inv * t.rotation;
        // A turn of under about a degree (two beyond 10 m) doesn't move the shine visibly.
        let far = t.translation.distance(cam_t.translation) > 10.0;
        let keep = if far { 0.99985 } else { 0.99996 };
        if last.get(&e).is_some_and(|q| q.dot(rot).abs() > keep) {
            continue;
        }
        last.insert(e, rot);
        let Some(mut mesh) = meshes.get_mut(&m.0) else { continue };
        let Some(bevy::mesh::VertexAttributeValues::Float32x3(n)) = mesh.attribute(Mesh::ATTRIBUTE_NORMAL) else {
            continue;
        };
        let uvs: Vec<[f32; 2]> = n
            .iter()
            .map(|n| {
                let v = rot * Vec3::from(*n);
                [0.5 + 0.5 * v.x, 0.5 - 0.5 * v.y]
            })
            .collect();
        mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uvs);
    }
}

pub fn material_for(
    materials: &mut Assets<StandardMaterial>,
    cache: &mut HashMap<(Option<usize>, SurfaceClass), Handle<StandardMaterial>>,
    handles: &[Handle<Image>],
    tex: Option<usize>,
    class: SurfaceClass,
) -> Handle<StandardMaterial> {
    cache
        .entry((tex, class))
        .or_insert_with(|| {
            materials.add(StandardMaterial {
                base_color_texture: tex.map(|i| handles[i].clone()),
                // Unreal modulation is 2x in gamma space (mid-gray leaves the background unchanged); in linear
                // terms that is a factor of 2^2.2 on the sampled texture. Deus Ex hides mesh sections this way.
                base_color: match (tex.is_some(), class) {
                    (true, SurfaceClass::Modulated) => {
                        Color::LinearRgba(LinearRgba::rgb(4.59, 4.59, 4.59))
                    }
                    (true, _) => Color::WHITE,
                    _ => Color::srgb(0.6, 0.6, 0.6),
                },
                unlit: true,
                double_sided: true,
                cull_mode: None,
                alpha_mode: match class {
                    SurfaceClass::Opaque => AlphaMode::Opaque,
                    SurfaceClass::Masked => AlphaMode::Mask(0.5),
                    SurfaceClass::Translucent => AlphaMode::Add,
                    SurfaceClass::Water => AlphaMode::Blend,
                    SurfaceClass::Modulated => AlphaMode::Multiply,
                },
                ..default()
            })
        })
        .clone()
}

fn bevy_rotation(rot: [i32; 3]) -> Quat {
    let m = rotator_to_bevy_mat3(rot);
    Quat::from_mat3(&Mat3::from_cols(
        Vec3::from(m[0]),
        Vec3::from(m[1]),
        Vec3::from(m[2]),
    ))
}

fn part_mesh(
    ma: &MeshActor,
    pi: usize,
    location: [f32; 3],
    level: &Level,
    scale_glow: f32,
) -> Mesh {
    let part = &ma.parts[pi];
    // Lit like Unreal lights actors: only by the lights that can see it (shadows darken it).
    let lights = crate::dynlight::lights_at(level, location, 32.0);
    let colors = light_part(part, location, ma.rotation, scale_glow, &lights);
    let pos: Vec<[f32; 3]> = part.positions.iter().map(|p| ue_to_bevy(*p)).collect();
    let nrm: Vec<[f32; 3]> = part.normals.iter().map(|n| [n[0], n[2], n[1]]).collect();
    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    );
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, pos);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, nrm);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, part.uvs.clone());
    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, colors);
    mesh.insert_indices(Indices::U32(part.indices.clone()));
    mesh
}

pub fn spawn_mesh_actors(
    commands: &mut Commands,
    level: &Level,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    handles: &[Handle<Image>],
) -> Blockers {
    let mut cache = HashMap::new();
    let mut blockers = Blockers {
        list: level.blockers.clone(),
        deco: HashMap::new(),
        pushable_mass: HashMap::new(),
    };
    let actor_blocker: HashMap<usize, usize> = level
        .blockers
        .iter()
        .enumerate()
        .map(|(i, c)| (c.actor, i))
        .collect();

    for (mi, ma) in level.mesh_actors.iter().enumerate() {
        let info = &level.actors[ma.actor];
        let p = &info.props;
        let physics = match find(p, "Physics") {
            Some(Value::Byte(b)) => *b,
            _ => 0,
        };
        let is_deco = find(p, "bPushable").is_some();
        // Pawns are saved slightly above the floor and dropped by physics at level start.
        let is_pawn = find(p, "GroundSpeed").is_some();
        let pushable = matches!(find(p, "bPushable"), Some(Value::Bool(true)));
        let mass = match find(p, "Mass") {
            Some(Value::Float(v)) => *v as f64,
            _ => 100.0,
        };
        let f = |n: &str| match find(p, n) {
            Some(Value::Float(v)) => *v as f64,
            _ => 0.0,
        };

        let mut parts = Vec::new();
        let parent = commands
            .spawn((
                Transform::from_translation(Vec3::from(ue_to_bevy(ma.location)))
                    .with_rotation(bevy_rotation(ma.rotation)),
                if dx_level::actors::out_of_world(p) || matches!(find(p, "bHidden"), Some(Value::Bool(true))) {
                    crate::scriptworld::mark_hidden(ma.actor, true);
                    Visibility::Hidden
                } else {
                    Visibility::default()
                },
            ))
            .id();
        for (pi, part) in ma.parts.iter().enumerate() {
            if part.indices.is_empty() {
                continue;
            }
            let mesh = part_mesh(ma, pi, ma.location, level, ma.scale_glow);
            // Animated parts are re-posed on the CPU (every frame where GPU animation is off: Mali phones), and Bevy
            // then recomputes the box of every posed mesh each frame. A fixed box round the first pose, every side as
            // long as its longest dimension and a quarter more, holds any pose (a standing body lying down too).
            let fixed = ma.anim.is_some().then(|| {
                use bevy::camera::primitives::MeshAabb;
                mesh.get_aabb().map(|mut a| {
                    let m = a.half_extents.max_element() * 1.25 + 0.1;
                    a.half_extents = bevy::math::Vec3A::splat(m);
                    a
                })
            });
            let h = meshes.add(mesh);
            let mat = material_for(materials, &mut cache, handles, part.texture, part.class);
            let child = commands
                .spawn((Mesh3d(h.clone()), MeshMaterial3d(mat)))
                .id();
            if let Some(Some(a)) = fixed {
                commands.entity(child).insert((a, bevy::camera::visibility::NoAutoAabb));
            }
            if part.env {
                commands.entity(child).insert(EnvMapped);
            }
            commands.entity(parent).add_child(child);
            parts.push((h, pi));
        }

        commands.entity(parent).insert(MeshActorRef(mi));
        if find(p, "ItemName").is_some() && find(p, "PickupMessage").is_some() {
            commands.entity(parent).insert(crate::pickups::PickupItem {
                actor: Some(ma.actor),
                class: info.class.clone(),
                props: std::sync::Arc::new(info.props.clone()),
            });
        }
        if ma.anim.is_some() {
            commands.entity(parent).insert(Animated {
                mesh_actor: mi,
                parts: parts.clone(),
                time: 0.0,
                clip: None,
                shown: None,
                shown_t: 0.0,
                tween: None,
                face: Face::default(),
                face_shown: None,
            });
        }
        // Decorations (and anything set to fall) get live physics.
        if is_deco || physics == 2 || is_pawn {
            let loc = info.location();
            let center = DVec3::new(loc[0] as f64, loc[1] as f64, loc[2] as f64);
            let draw = DVec3::new(
                ma.location[0] as f64,
                ma.location[1] as f64,
                ma.location[2] as f64,
            );
            let blocker = actor_blocker.get(&ma.actor).copied();
            let body = Body {
                location: center,
                velocity: DVec3::ZERO,
                physics: if physics == 2 || (is_pawn && physics == 1) {
                    BodyPhysics::Falling
                } else {
                    BodyPhysics::None
                },
                radius: f("CollisionRadius").max(1.0),
                height: f("CollisionHeight").max(1.0),
                landed_vz: None,
                edge_hops: 0,
            };
            if let Some(b) = blocker {
                blockers.deco.insert(b, parent);
                if pushable && mass <= 100.0 {
                    blockers.pushable_mass.insert(b, mass);
                }
            }
            commands.entity(parent).insert(Deco {
                body,
                blocker,
                mass,
                pushable,
                pre: draw - center,
                rotation: ma.rotation,
                scale_glow: ma.scale_glow,
                parts,
                mesh_actor: mi,
                last_lit: draw,
                spun: false,
                name: info.name.clone(),
                start: center,
                buoyancy: f("Buoyancy"),
                floating: matches!(find(p, "bFloating"), Some(Value::Bool(true))),
                orig_rot: ma.rotation,
                thrown_by_player: false,
                thrown_body: false,
                push_snd: 0.0,
                falls: physics == 2 || is_pawn,
                rest_z: None,
            });
        }
    }
    blockers
}

/// Push decorations the player bumped into (DeusExDecoration.Bump).
pub fn apply_pushes(
    bumped: &[usize],
    pusher_loc: DVec3,
    pusher_height: f64,
    pusher_vel: DVec3,
    blockers: &Blockers,
    decos: &mut Query<&mut Deco>,
) {
    for b in bumped {
        let Some(&e) = blockers.deco.get(b) else {
            continue;
        };
        let Ok(mut d) = decos.get_mut(e) else {
            continue;
        };
        // Cart.Bump replaces DeusExDecoration.Bump (hanging.rs).
        if !d.pushable || crate::hanging::is_cart(*b) {
            continue;
        }
        // Not when bumped from above or below.
        if (d.body.location.z - pusher_loc.z).abs() >= d.body.height + pusher_height - 1.0 {
            continue;
        }
        if let Some((v, scale)) = push_velocity(pusher_vel, d.mass, crate::carry::muscle_mult()) {
            if v.length_squared() > 0.0 {
                d.body.velocity = v;
                // Multiplayer: this player's push - his to report for a moment (netplay).
                crate::netplay::deco_touched(*b);
                if !d.floating && d.mass > 15.0 {
                    d.push_snd = 0.2;
                }
                if d.body.physics != BodyPhysics::Falling {
                    d.body.physics = BodyPhysics::Rolling;
                }
                // Fake spin depending on where it was pushed from.
                let to = pusher_loc - d.body.location;
                let world_yaw = (to.y.atan2(to.x) / std::f64::consts::TAU * 65536.0) as i32;
                let spin = push_spin(world_yaw - d.rotation[1], scale);
                d.rotation[1] += spin;
                d.spun = true;
            }
        }
    }
}

/// How much of a body is under water (0..1): the share of points from its bottom to its top that lie in a water
/// zone, and that zone's fluid friction.
fn immersion(level: &dx_level::Level, c: DVec3, height: f64) -> (f64, f64) {
    let mut wet = 0;
    let mut fric = 0.0;
    const N: usize = 8;
    for i in 0..N {
        let z = c.z - height + 2.0 * height * (i as f64 + 0.5) / N as f64;
        let zone = level.collision.zone_at(DVec3::new(c.x, c.y, z));
        if let Some(Some(f)) = level.zone_water.get(zone.max(0) as usize) {
            wet += 1;
            fric = *f as f64;
        }
    }
    (wet as f64 / N as f64, fric)
}

/// Decoration physics: falling (with buoyancy and drag in water), rolling when pushed, bFloating rocking on
/// the waves, and the landing thud (a LoudNoise; falls faster than 500 hurt the object).
#[allow(clippy::too_many_arguments)]
/// The decoration whose path deco_physics prints (loader's throwbody test).
pub static BODY_LOG: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

pub fn deco_physics(
    time: Res<Time>,
    level: Res<crate::LevelRes>,
    mut blockers: ResMut<Blockers>,
    mut q: Query<(&mut Deco, &mut Transform)>,
    mut meshes: ResMut<Assets<Mesh>>,
    walk_test: Option<Res<crate::WalkTest>>,
    movers: Option<Res<crate::movers::Movers>>,
    (mut noises, mut deco_hits): (
        ResMut<crate::stealth::Noises>,
        ResMut<crate::destruct::DecoHits>,
    ),
) {
    let _prof = crate::prof::scope("actors::deco_physics");
    let dt = if walk_test.is_some() {
        1.0 / 60.0
    } else {
        time.delta_secs_f64().min(0.1)
    };
    if dt <= 0.0 {
        return;
    }
    let t = time.elapsed_secs_f64();
    let level = &level.0;
    let log_name = BODY_LOG.lock().ok().and_then(|g| g.clone());
    for (mut d, mut tf) in &mut q {
        let d = &mut *d;
        if log_name.as_deref() == Some(d.name.as_str()) && (t * 5.0).floor() != ((t - dt) * 5.0).floor() {
            println!(
                "BODY {} at {:.0?} vel {:.0?} {:?} size r{:.0} h{:.0} draw {:.0?}",
                d.name, d.body.location, d.body.velocity, d.body.physics, d.body.radius, d.body.height, tf.translation
            );
        }
        // DeusExDecoration.Tick: rock gently while floating (a 4 second cycle around the resting rotation).
        let mut bob = 0.0;
        if d.floating {
            let ang = std::f64::consts::TAU * t / 4.0;
            let o = d.orig_rot;
            // Plus riding the water's swell (water.rs): up and down with the surface and tilted with its slope.
            // (The water's own clock: the shader's swell runs on Bevy's hour-wrapped globals time.)
            let (h, pitch, roll) = crate::water::bob(d.body.location, time.elapsed_secs_wrapped_f64());
            bob = h;
            d.rotation = [
                o[0] + (ang.sin() * 512.0) as i32 + pitch,
                o[1] + (ang.sin() * 256.0) as i32,
                o[2] + (ang.cos() * 512.0) as i32 + roll,
            ];
            d.spun = true;
        }
        if d.spun {
            d.spun = false;
            tf.rotation = bevy_rotation(d.rotation);
        }
        if d.push_snd > 0.0 {
            d.push_snd -= dt as f32;
            let props = &level.actors[level.mesh_actors[d.mesh_actor].actor].props;
            if let Some(snd) = crate::sound::prop(props, "PushSound") {
                crate::sound::hold(
                    crate::sound::key_of(&d.name),
                    &snd,
                    Some(d.body.location),
                    1.0,
                    128.0,
                    1.0,
                );
            }
        }
        if d.body.physics == BodyPhysics::None {
            if d.floating {
                let draw = d.body.location + d.pre + DVec3::new(0.0, 0.0, bob);
                tf.translation = Vec3::from(ue_to_bevy([draw.x as f32, draw.y as f32, draw.z as f32]));
            }
            continue;
        }
        let steps = (dt / (1.0 / 120.0)).ceil().max(1.0) as usize;
        let mut moved = false;
        let mut landed = None;
        let mut landed_flat = glam::DVec2::ZERO;
        let mut wet_now = 0.0;
        for _ in 0..steps {
            let h = dt / steps as f64;
            let world = World {
                level,
                blockers: &blockers.list,
                ignore: d.blocker,
                pushable: None,
                movers: movers.as_deref().map(|m| m.rt.as_slice()),
            };
            // In water: buoyancy (Buoyancy/Mass of the submerged share) against gravity, and fluid friction.
            let (wet, fric) = if d.body.physics == BodyPhysics::Falling {
                immersion(level, d.body.location, d.body.height)
            } else {
                (0.0, 0.0)
            };
            wet_now = wet;
            let mut g = -950.0;
            if wet > 0.0 {
                let net = if d.mass > 0.0 {
                    d.buoyancy / d.mass * wet
                } else {
                    0.0
                };
                g *= 1.0 - net;
                d.body.velocity *= (1.0 - fric * wet * h).max(0.0);
            }
            let before = d.body.velocity;
            let m = d.body.tick(&world, DVec3::new(0.0, 0.0, g), 8.0, h);
            moved |= m;
            if let Some(vz) = d.body.landed_vz {
                // (An overhaul has the unconscious die of a hard fall.)
                if d.thrown_by_player && vz < -600.0 && rule!("bUnconsciousFallDamage") {
                    crate::optfixes::body_fell(d.body.location);
                }
                landed = Some(vz);
                landed_flat = before.truncate();
                if let Some(z) = d.rest_z.take() {
                    if (0.0..0.5).contains(&(z - d.body.location.z)) {
                        d.body.location.z = z;
                    }
                }
            }
        }
        // ZoneChange: buoyant things in water start floating; out of it they stop.
        if wet_now > 0.0 && !d.floating && d.buoyancy > d.mass {
            d.floating = true;
            d.orig_rot = d.rotation;
        } else if wet_now == 0.0 && d.floating && d.body.physics == BodyPhysics::Falling {
            d.floating = false;
            d.rotation = d.orig_rot;
            d.spun = true;
        }
        // A thrown body (ours, the user's ask: like a thrown crate): a thud, then it slides on along the floor.
        if let (Some(_), true) = (landed, d.thrown_body) {
            d.thrown_body = false;
            d.thrown_by_player = false;
            crate::sound::play("DeusExSounds.Generic.BodyThud", d.body.location, 1.0, 0.0, 1.0);
            noises.0.push(crate::stealth::Noise {
                pos: d.body.location,
                volume: 1.0,
                radius: 512.0,
                maker: None,
                instigator: Some(crate::ai::Target::Player),
                kind: crate::stealth::NoiseKind::Loud,
            });
            if landed_flat.length() > 40.0 {
                d.body.velocity = (landed_flat * 0.6).extend(0.0);
                d.body.physics = BodyPhysics::Rolling;
            }
            landed = None;
        }
        if let Some(vz) = landed {
            // DeusExMover.SupportActor: landing on a door or lift faster than 500 "stomps" it,
            // 1 - standingMass / Mass x Velocity.Z / 30 damage.
            if vz < -500.0 {
                if let Some(mv) = movers.as_ref() {
                    let c = d.body.location;
                    let foot = c - DVec3::new(0.0, 0.0, d.body.height + 8.0);
                    if let Some((i, _)) = crate::movers::mover_on_line(level, &mv.rt, c, foot) {
                        let base_mass = match find(&level.actors[level.movers[i].actor].props, "Mass") {
                            Some(Value::Float(m)) => *m as f64,
                            _ => 100.0,
                        }
                        .max(1.0);
                        let dmg = 1.0 - d.mass.max(1.0) / base_mass * vz / 30.0;
                        crate::movers::damage_mover(i, dmg as f32, "stomped");
                    }
                }
            }
            // Landed: lie flat; a thud loud enough for pawns to come looking, blamed on whoever threw it.
            d.rotation[0] = 0;
            d.rotation[2] = 0;
            d.spun = true;
            if vz <= -200.0 {
                // DeusExDecoration.Landed: a hit sound by FragType and Mass.
                let props = &level.actors[level.mesh_actors[d.mesh_actor].actor].props;
                let frag = match find(props, "fragType") {
                    Some(Value::Path(p)) => p.rsplit('.').next().unwrap_or("").to_string(),
                    _ => String::new(),
                };
                let base = match frag.as_str() {
                    "WoodFragment" => Some("WoodHit"),
                    "MetalFragment" => Some("MetalHit"),
                    "PlasticFragment" => Some("PlasticHit"),
                    "GlassFragment" => Some("GlassHit"),
                    _ => Some("PaperHit"),
                };
                if let Some(b) = base {
                    crate::sound::play(
                        &format!(
                            "DeusExSounds.Generic.{b}{}",
                            if d.mass <= 20.0 { 1 } else { 2 }
                        ),
                        d.body.location,
                        1.0,
                        0.0,
                        1.0,
                    );
                }
                let by = if d.thrown_by_player {
                    Some(crate::ai::Target::Player)
                } else {
                    None
                };
                noises.0.push(crate::stealth::Noise {
                    pos: d.body.location,
                    volume: 1.0,
                    radius: 768.0,
                    maker: None,
                    instigator: by,
                    kind: crate::stealth::NoiseKind::Loud,
                });
            }
            // Enhancement (Thrown Objects Make Noise): anything the player throws is heard landing, however softly,
            // further for heavy things, and every armed pawn in earshot goes to look.
            if d.thrown_by_player && crate::stealth::thrown_noise() && (vz <= -60.0 || landed_flat.length() > 60.0) {
                noises.0.push(crate::stealth::Noise {
                    pos: d.body.location,
                    volume: 1.0,
                    radius: (600.0 + d.mass as f32 * 6.0).clamp(600.0, 1400.0),
                    maker: None,
                    instigator: Some(crate::ai::Target::Player),
                    kind: crate::stealth::NoiseKind::Alert,
                });
            }
            // DeusExDecoration.Landed: explosives go off landing faster than 425 in any direction, others when
            // falling faster than 500.
            let explosive = matches!(
                find(
                    &level.actors[level.mesh_actors[d.mesh_actor].actor].props,
                    "bExplosive"
                ),
                Some(Value::Bool(true))
            );
            let land_speed = (vz * vz + d.body.velocity.truncate().length_squared()).sqrt();
            if vz < -500.0 || (explosive && land_speed > 425.0) {
                if let Some(b) = d.blocker {
                    deco_hits.0.push(crate::destruct::DecoHit {
                        blocker: b,
                        damage: (1.0 - vz / 30.0) as f32,
                        damage_type: "Fell",
                    });
                }
            }
            d.thrown_by_player = false;
        }
        if !moved && !d.floating {
            continue;
        }
        if let Some(b) = d.blocker {
            blockers.list[b].center = d.body.location;
        }
        let draw = d.body.location + d.pre + DVec3::new(0.0, 0.0, bob);
        tf.translation = Vec3::from(ue_to_bevy([draw.x as f32, draw.y as f32, draw.z as f32]));
        // Re-light when it has moved noticeably or come to rest.
        if draw.distance(d.last_lit) > 12.0 {
            let ma = &level.mesh_actors[d.mesh_actor];
            let loc = [draw.x as f32, draw.y as f32, draw.z as f32];
            // Walking into a shadow darkens a pawn (only the lights that can see it count).
            let c = d.body.location;
            let lit_by = crate::dynlight::lights_at(level, [c.x as f32, c.y as f32, c.z as f32], d.body.height as f32);
            for (h, pi) in &d.parts {
                if let Some(mut m) = meshes.get_mut(h) {
                    m.insert_attribute(
                        Mesh::ATTRIBUTE_COLOR,
                        light_part(
                            &ma.parts[*pi],
                            loc,
                            d.rotation,
                            d.scale_glow,
                            &lit_by,
                        ),
                    );
                }
            }
            d.last_lit = draw;
        }
    }
}

/// The sequence (start, frame count) and fractional frame an animated actor is showing.
pub fn current_frame(a: &Animated, anim: &dx_level::actors::ActorAnim) -> (usize, usize, f32) {
    match a.clip.as_ref() {
        Some(c) => {
            let fr = if c.looping {
                c.frame()
            } else {
                c.frame().min(c.frames as f32 - 1.001)
            };
            (c.start, c.frames, fr)
        }
        None => (
            anim.seq_start,
            anim.seq_frames,
            anim.start_frame + a.time * anim.rate,
        ),
    }
}

/// Play looping vertex animations: interpolate between keyframes and rewrite the mesh positions.
pub fn animate(
    time: Res<Time>,
    level: Res<crate::LevelRes>,
    mut q: Query<(Entity, &mut Animated, Option<&Children>, &GlobalTransform, Option<&crate::gpuanim::GpuAnimated>)>,
    seen: Query<&ViewVisibility>,
    cam: Query<&GlobalTransform, (With<crate::FlyCam>, Without<crate::SkyCam>)>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut tags: Query<&mut bevy::mesh::MeshTag>,
    mut map_gen: Local<u64>,
    mut cpu_blended: Local<std::collections::HashSet<Entity>>,
    mut tick: Local<u32>,
) {
    // A new map (loader.rs): start this system's per-map state over.
    if crate::loader::new_map(&mut map_gen) {
        cpu_blended.clear();
    }
    let _prof = crate::prof::scope("actors::animate");
    let dt = time.delta_secs().min(0.1);
    if dt <= 0.0 {
        crate::prof::PAUSED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }
    *tick = tick.wrapping_add(1);
    let eye = cam.iter().next().map(|t| t.translation());
    let (mut n_all, mut n_vis, mut n_up, mut n_verts, mut n_gpu) = (0, 0, 0, 0usize, 0);
    for (ent, mut a, kids, gt, on_gpu) in &mut q {
        n_all += 1;
        // Like Unreal, only meshes that were drawn last frame get their vertices posed (the clocks still run);
        // re-posing and re-uploading every pawn on the island every frame was the biggest per-frame cost.
        let visible = kids.is_none_or(|k| {
            k.iter()
                .any(|c| seen.get(c).map_or(true, |v| v.get()))
        });
        if !visible {
            a.time += dt.min(0.1);
            if let Some(c) = a.clip.as_mut() {
                c.t += dt;
            }
            if let Some(tw) = a.tween.as_mut() {
                tw.1 = tw.2;
            }
            a.shown = None;
            continue;
        }
        n_vis += 1;
        // Far away (over ~30 m) a pose every third frame is plenty; the clocks keep running in between. Phones
        // (CPU posing, every pose re-sent to the GPU) step it by distance: every frame within 10 m, then every 2nd,
        // 3rd and 4th frame past 10, 20 and 40 m.
        let d2 = eye.map_or(0.0, |e| e.distance_squared(gt.translation()));
        let stride = if crate::platform::phone() {
            if d2 > 40.0 * 40.0 { 4 } else if d2 > 20.0 * 20.0 { 3 } else if d2 > 10.0 * 10.0 { 2 } else { 1 }
        } else if d2 > 30.0 * 30.0 {
            3
        } else {
            1
        };
        // (Posing on the GPU costs next to nothing, so those are posed every frame at any distance.)
        if on_gpu.is_none() && stride > 1 && (tick.wrapping_add(ent.index_u32())) % stride != 0 && a.shown.is_some() {
            a.time += dt;
            if let Some(c) = a.clip.as_mut() {
                c.t += dt;
            }
            continue;
        }
        // Time stands still (a menu, a message box): the pose on screen stays. (A blend that had just begun used to
        // begin again every frame here, posed on the CPU and sent to the GPU anew: 60,000 vertices a frame.)
        if dt <= 0.0 && a.shown.is_some() {
            continue;
        }
        a.time += dt;
        let a = &mut *a;
        let ma = &level.0.mesh_actors[a.mesh_actor];
        let Some(anim) = &ma.anim else { continue };
        // A new sequence (or the same one restarted) blends in from the pose on screen over 0.1 s, as PlayAnim's
        // TweenTime does, instead of snapping; its own clock waits for the blend.
        let smooth = smooth_on();
        let clip_key = a.clip.as_ref().map(|c| (c.start, c.t));
        if let (Some((start, t)), Some(prev)) = (clip_key, a.shown) {
            let changed = start != prev.0 || t + 1e-4 < a.shown_t;
            if changed && t <= dt + 1e-4 {
                // Smooth Animation: a different sequence blends in longer; the same one restarted (the next shot)
                // keeps the short tween.
                let len = if smooth && start != prev.0 { SMOOTH_TWEEN } else { TWEEN_TIME };
                a.tween = Some((prev, 0.0, len));
            }
        } else if let (None, Some(prev), true, None) = (clip_key, a.shown, smooth, a.tween) {
            // Smooth Animation: back to the idle loop (the clip ended or was dropped) blends too.
            if prev.0 != anim.seq_start {
                a.tween = Some((prev, 0.0, SMOOTH_TWEEN));
            }
        }
        // Seconds into the tween (None: not tweening).
        let tween_t = if let Some(tw) = a.tween.as_mut() {
            tw.1 += dt;
            if tw.1 >= tw.2 {
                a.tween = None;
                None
            } else {
                Some(tw.1)
            }
        } else {
            None
        };
        // Either an override clip (played from its own clock) or the idle loop. The clock waits the original
        // TweenTime only, however long the blend (Smooth Animation): shots and blows keep their frames' timing.
        if let Some(c) = a.clip.as_mut() {
            if tween_t.is_some_and(|t| t < TWEEN_TIME) {
                c.t = 0.0;
            } else {
                c.t += dt;
            }
        }
        let (start, frames, f) = current_frame(a, anim);
        let f = if frames <= 1 { 0.0 } else { f };
        a.shown_t = a.clip.as_ref().map(|c| c.t).unwrap_or(0.0);
        let face = update_face(&mut a.face, &anim.mesh, dt);
        // A held pose (single-frame sequence, finished one-shot) only needs uploading once.
        // (A GPU-posed mesh that was blended on the CPU last frame gets its tag back even if the pose held.)
        if (a.tween.is_none() && a.shown == Some((start, frames, f)) && a.face_shown == face && !cpu_blended.contains(&ent))
            || crate::prof::NO_POSE.load(std::sync::atomic::Ordering::Relaxed)
        {
            continue;
        }
        a.face_shown = face;
        n_up += 1;
        let still = seq_start(&anim.mesh, "Still").map_or(0, |s| s.0);
        let blend = a.tween.map(|(from, e, len)| {
            let x = (e / len).clamp(0.0, 1.0);
            // (Smooth Animation eases in and out of the blend.)
            (from, if smooth { x * x * (3.0 - 2.0 * x) } else { x })
        });
        a.shown = Some(match blend {
            // Mid-blend the "shown" pose is the target; a further change re-blends from there (close enough).
            Some(_) => (start, frames, f),
            None => (start, frames, f),
        });
        if on_gpu.is_some() {
            // A plain frame pair is posed by the vertex shader from the part's MeshTag; a tween or face blend
            // is posed below on the CPU this frame (tag SENTINEL = use the mesh's positions).
            let (fa, fb, ft) = crate::gpuanim::frame_pair(start, frames, f);
            let tag = match (blend, &face) {
                (None, None) => crate::gpuanim::encode(fa, fb, ft),
                _ => None,
            };
            if let Some(kids) = kids {
                let want = tag.unwrap_or(crate::gpuanim::SENTINEL);
                for c in kids.iter() {
                    if let Ok(mut t) = tags.get_mut(c) {
                        if t.value != want {
                            t.value = want;
                        }
                    }
                }
            }
            if tag.is_some() {
                cpu_blended.remove(&ent);
                n_gpu += 1;
                continue;
            }
            cpu_blended.insert(ent);
        }
        for (h, pi) in &a.parts {
            let part = &ma.parts[*pi];
            let Some(mut m) = meshes.get_mut(h) else {
                continue;
            };
            let pos = part
                .vert_ids
                .iter()
                .map(|&v| {
                    let mut p = anim.mesh.sample(start, frames, f, v as usize);
                    if let Some(((s0, n0, f0), k)) = blend {
                        let q = anim.mesh.sample(s0, n0, f0, v as usize);
                        for i in 0..3 {
                            p[i] = q[i] + (p[i] - q[i]) * k;
                        }
                    }
                    if let Some(key) = &face {
                        let o = face_offset(&anim.mesh, key, still, v as usize);
                        for i in 0..3 {
                            p[i] += o[i];
                        }
                    }
                    ue_to_bevy([
                        p[0] * anim.draw_scale,
                        p[1] * anim.draw_scale,
                        p[2] * anim.draw_scale,
                    ])
                });
            n_verts += part.vert_ids.len();
            // Rewrite the positions in place (no new buffer per frame).
            match m.attribute_mut(Mesh::ATTRIBUTE_POSITION) {
                Some(bevy::mesh::VertexAttributeValues::Float32x3(dst)) if dst.len() == part.vert_ids.len() => {
                    for (d, p) in dst.iter_mut().zip(pos) {
                        *d = p;
                    }
                }
                _ => m.insert_attribute(Mesh::ATTRIBUTE_POSITION, pos.collect::<Vec<[f32; 3]>>()),
            }
        }
    }
    if crate::prof::on() {
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        if N.fetch_add(1, std::sync::atomic::Ordering::Relaxed).is_multiple_of(5) {
            println!("PROF animate: {n_all} animated, {n_vis} visible, {n_up} posed ({n_gpu} on the GPU), {n_verts} CPU verts");
        }
    }
}

/// Poses vertex-animated mesh parts at frame `f` of the sequence at `start`, writing the positions into the
/// meshes in place (no new buffers; the birds, fish and trash paper used to allocate theirs every frame).
pub fn pose_parts_in_place(meshes: &mut Assets<Mesh>, mesh: &dx_level::actors::AnimMesh, start: usize, frames: usize, f: f32, parts: &[dx_level::actors::MeshPart], handles: &[Handle<Mesh>]) {
    for (pi, hm) in handles.iter().enumerate() {
        let Some(part) = parts.get(pi) else { continue };
        let Some(mut m) = meshes.get_mut(hm) else { continue };
        let pos = part.vert_ids.iter().map(|&v| ue_to_bevy(mesh.sample(start, frames, f, v as usize)));
        match m.attribute_mut(Mesh::ATTRIBUTE_POSITION) {
            Some(bevy::mesh::VertexAttributeValues::Float32x3(dst)) if dst.len() == part.vert_ids.len() => {
                for (d, p) in dst.iter_mut().zip(pos) {
                    *d = p;
                }
            }
            _ => m.insert_attribute(Mesh::ATTRIBUTE_POSITION, pos.collect::<Vec<[f32; 3]>>()),
        }
    }
}
