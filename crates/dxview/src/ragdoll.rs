//! Ragdolls (enhancement "Ragdolls", with Skeletal Characters): a person on a rebuilt body goes limp at once on
//! the killing (or knock-out) blow, carrying the hit's push and how they were moving. Avian rigid bodies (capsules)
//! stand for the hips, chest, head, upper and lower arms and legs, held together by spherical joints with swing /
//! twist limits; every other bone keeps its pose relative to the bone it hangs from (hands, feet, fingers, the
//! coat). The level is solid to them through static triangle colliders built from the drawn BSP, a cell at a time
//! around each body. Once a body has lain still for a moment (or after a while), its physics is removed and the
//! pose stays. Explosions still gib (ai.rs / effects.rs).
//!
//! Posable Bodies (setting PosableBodies, ours, with Ragdolls): bodies are dragged, not picked up. Use (right click,
//! the pad's X) on a ragdolled body first searches it as before; once there's nothing left on it, Use takes hold of
//! the part under the crosshair - a wrist, an ankle, the head, the collar, the hips - and drags it: that point is
//! pulled toward a spot in front of the view (on a spring, so the joints and the floor have their say) and the rest
//! of the body hangs limp from it and drags along the ground. The player walks slower while dragging, can't lift
//! the hold much above the waist, the mouse wheel draws it nearer or further, Fire gives the body a shove and lets go,
//! Use lets go. The body keeps the pose it's left in. The AI finds a dragged body where it now lies (body_spot),
//! so bodies can be hidden. A body already at rest gets its physics back for it (a wake, no push). The classic
//! pickup (POVCorpse) is used only for bodies that never ragdolled.

use avian3d::prelude::*;
use bevy::prelude::*;
use glam::DVec3;
use std::collections::HashMap;
use std::sync::Mutex;

use crate::skeletal::SkelBody;

/// The blocker number a Death for JC himself carries.
pub const PLAYER: usize = usize::MAX;

/// JC's body when he dies on a rebuilt body (death.rs then hides its vertex-animated one).
#[derive(Component)]
pub struct PlayerBody;

static PLAYER_ON: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// JC fell as a ragdoll (death.rs hides its own death body).
pub fn player_ragdoll() -> bool {
    PLAYER_ON.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn enabled() -> bool {
    setting!("Ragdolls") > 0.5 && crate::skeletal::enabled()
}

/// A killing / knock-out blow (ai.rs), Unreal space.
pub struct Death {
    pub blocker: usize,
    pub hit: DVec3,
    pub from: DVec3,
    pub damage: f32,
    pub vel: DVec3,
}

static DEATHS: Mutex<Vec<Death>> = Mutex::new(Vec::new());
/// Bodies at rest to give their physics back without a push (Posable Bodies), by pawn blocker.
static WAKES: Mutex<Vec<usize>> = Mutex::new(Vec::new());

pub fn request(d: Death) {
    if let Ok(mut g) = DEATHS.lock() {
        g.push(d);
    }
}

/// Ragdolls simulating at once, and how far from the player one may start (Unreal units, ~40 m).
const MAX_ACTIVE: usize = 6;
const FAR_UNITS: f64 = 2100.0;

/// Unreal gravity (950 units / s²) in Bevy metres.
const GRAVITY: f32 = 950.0 / 52.5;
/// World cells for the static colliders (metres).
const CELL: f32 = 8.0;
const LAYER_RAG: u32 = 1 << 1;
const LAYER_WORLD: u32 = 1 << 0;
/// Longest a ragdoll simulates (seconds), and how long it must lie still before it's frozen.
const MAX_LIFE: f32 = 12.0;
const STILL_FOR: f32 = 1.5;
/// Below this (m/s) a body counts as lying still.
const STILL_SPEED: f32 = 0.35;

pub struct RagdollPlugin;

impl Plugin for RagdollPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(PhysicsPlugins::default())
            .insert_resource(Gravity(Vec3::NEG_Y * GRAVITY))
            // More solver substeps: an eleven-body chain with limits and muscles settles without the jitter six gave.
            .insert_resource(SubstepCount(10))
            // Overlaps are pushed apart gently: a body let go with a limb pulled into a wall or the floor used to be
            // thrown about by 4 m/s corrections (flip-flopping on the ground).
            .insert_resource(avian3d::dynamics::solver::SolverConfig { max_overlap_solve_speed: 0.6, ..default() })
            .add_systems(FixedUpdate, (muscle_system, hand_system))
            .init_resource::<RagWorld>()
            .add_systems(Update, (player_body_system.before(start_system), start_system.after(crate::skeletal::pose_system)))
            .add_systems(PostUpdate, drive_system.before(bevy::transform::TransformSystems::Propagate))
            .add_systems(Update, follow_movers_system)
            .add_systems(Update, grab_system.after(crate::fly).before(crate::carry::carry_system).before(start_system))
            .add_systems(Update, grab_test_system.after(crate::fly).before(grab_system))
            .add_systems(First, pause_system);
        // Avian puts dozens of small systems in FixedPostUpdate. Handed out one by one to worker threads they cost
        // close to a millisecond a frame in scheduling alone, idle or not; run in order on one thread they're
        // nearly free, and the solver's own parallel loops still spread over the workers while a body falls.
        app.edit_schedule(FixedPostUpdate, |s| {
            s.set_executor(bevy::ecs::schedule::SingleThreadedExecutor::new());
        });
    }
}

/// The physics clock runs only while a ragdoll is falling: with nothing to simulate Avian's step (broad phase,
/// solver, six substeps) still cost a couple of milliseconds a frame - most of the game, and all of it with
/// Ragdolls off. Paused, its schedule doesn't run at all.
fn pause_system(
    bodies: Query<&RigidBody>,
    mut time: ResMut<Time<Physics>>,
    mut config: ResMut<avian3d::physics_transform::PhysicsTransformConfig>,
) {
    let pending = DEATHS.lock().is_ok_and(|d| !d.is_empty());
    let live = pending || bodies.iter().any(|b| *b == RigidBody::Dynamic);
    if live && time.is_paused() {
        time.unpause();
    } else if !live && !time.is_paused() {
        time.pause();
    }
    // Avian propagates every transform in the world before each physics step, paused or not (half a millisecond of
    // the main thread for nothing while no ragdoll falls).
    if config.propagate_before_physics != live {
        config.propagate_before_physics = live;
    }
}

/// One limb or the trunk: the bone whose head it starts at and the bone whose head is its far end.
struct PartDef {
    bone: &'static str,
    tail: &'static str,
    /// Extend past the tail (the head's top, the hand, the foot) by this fraction of the length.
    extend: f32,
    radius: f32,
    parent: Option<usize>,
    /// Joint limits (radians): swing half-angle, twist either way.
    swing: f32,
    twist: f32,
    hinge: Option<(f32, f32)>,
    /// Ball joints: the joint's neutral direction in the parent's frame (along the parent's bone, forward, out to
    /// the part's own side) - the middle of the range the limb really has, so the cone is anatomical, not centred
    /// on whatever pose the body died in (hips flex far forward and barely back, arms hang down and forward).
    neutral: [f32; 3],
    /// Mass (kg) for a 75 kg body (Winter's segment fractions): the trunk carries the fall, limbs follow it.
    mass: f32,
    /// Muscle tone: how long (s) this part keeps fighting to hold the pose it died in (legs give first, the neck
    /// last) and how hard (1/s^2 per radian of error).
    tone: f32,
    gain: f32,
}

/// Hinged parts (knees, elbows): `hinge` = Some(range of the bend in radians, about the body's left-to-right axis -
/// negative swings the part backward, as a knee bends; positive forward, as an elbow). Spherical parts use swing /
/// twist; hinges ignore them.
const PARTS: &[PartDef] = &[
    PartDef { bone: "DEF-spine", tail: "DEF-spine.002", extend: 0.0, radius: 0.13, parent: None, swing: 0.0, twist: 0.0, hinge: None, neutral: [1.0, 0.0, 0.0], mass: 11.0, tone: 0.6, gain: 0.0 },
    // The spine bends forward more than back, and hardly twists.
    PartDef { bone: "DEF-spine.003", tail: "DEF-spine.005", extend: 0.0, radius: 0.15, parent: Some(0), swing: 0.42, twist: 0.22, hinge: None, neutral: [1.0, 0.18, 0.0], mass: 21.0, tone: 0.7, gain: 120.0 },
    PartDef { bone: "DEF-spine.005", tail: "DEF-spine.006", extend: 1.6, radius: 0.1, parent: Some(1), swing: 0.6, twist: 0.7, hinge: None, neutral: [1.0, 0.12, 0.0], mass: 5.5, tone: 0.85, gain: 90.0 },
    // Shoulders: centred on an arm hanging a little forward and out; it can't swing far behind the back.
    PartDef { bone: "DEF-upper_arm.L", tail: "DEF-forearm.L", extend: 0.0, radius: 0.05, parent: Some(1), swing: 1.45, twist: 0.7, hinge: None, neutral: [-1.0, 0.35, 0.35], mass: 2.1, tone: 0.35, gain: 60.0 },
    PartDef { bone: "DEF-forearm.L", tail: "DEF-hand.L", extend: 0.45, radius: 0.045, parent: Some(3), swing: 0.0, twist: 0.0, hinge: Some((-0.05, 2.4)), neutral: [1.0, 0.0, 0.0], mass: 1.6, tone: 0.3, gain: 50.0 },
    PartDef { bone: "DEF-upper_arm.R", tail: "DEF-forearm.R", extend: 0.0, radius: 0.05, parent: Some(1), swing: 1.45, twist: 0.7, hinge: None, neutral: [-1.0, 0.35, 0.35], mass: 2.1, tone: 0.35, gain: 60.0 },
    PartDef { bone: "DEF-forearm.R", tail: "DEF-hand.R", extend: 0.45, radius: 0.045, parent: Some(5), swing: 0.0, twist: 0.0, hinge: Some((-0.05, 2.4)), neutral: [1.0, 0.0, 0.0], mass: 1.6, tone: 0.3, gain: 50.0 },
    // Hips: flex ~80 deg forward, ~15 back, ~50 out; little twist.
    PartDef { bone: "DEF-thigh.L", tail: "DEF-shin.L", extend: 0.0, radius: 0.075, parent: Some(0), swing: 0.88, twist: 0.3, hinge: None, neutral: [-1.0, 0.62, 0.08], mass: 8.0, tone: 0.22, gain: 70.0 },
    PartDef { bone: "DEF-shin.L", tail: "DEF-foot.L", extend: 0.15, radius: 0.055, parent: Some(7), swing: 0.0, twist: 0.0, hinge: Some((-2.3, 0.05)), neutral: [1.0, 0.0, 0.0], mass: 4.3, tone: 0.18, gain: 60.0 },
    PartDef { bone: "DEF-thigh.R", tail: "DEF-shin.R", extend: 0.0, radius: 0.075, parent: Some(0), swing: 0.88, twist: 0.3, hinge: None, neutral: [-1.0, 0.62, 0.08], mass: 8.0, tone: 0.22, gain: 70.0 },
    PartDef { bone: "DEF-shin.R", tail: "DEF-foot.R", extend: 0.15, radius: 0.055, parent: Some(9), swing: 0.0, twist: 0.0, hinge: Some((-2.3, 0.05)), neutral: [1.0, 0.0, 0.0], mass: 4.3, tone: 0.18, gain: 60.0 },
];

/// One joint's muscles (see `muscle_system`): parent and child body (indices into Ragdoll.bodies), the child's
/// rotation relative to the parent at the start (the pose to hold), the part's tone time and gain, and each body's
/// inertia across its bone (kg m^2) to share the correction between them.
#[derive(Clone, Copy)]
struct Muscle {
    parent: usize,
    child: usize,
    rest: Quat,
    tone: f32,
    gain: f32,
    ip: f32,
    ic: f32,
}

/// Cylinder inertia of a part: (across the bone, along it). Thin limbs barely resist spinning about their own
/// length, which is what made them whirl and corkscrew; that axis is raised to a share of the other (the usual
/// ragdoll inertia fix).
fn part_inertia(m: f32, r: f32, len: f32) -> (f32, f32) {
    let across = m * (3.0 * r * r + len * len) / 12.0;
    let along = (0.5 * m * r * r).max(across * 0.3);
    (across, along)
}

/// Bones hung straight off the rig root (the export flattens Rigify's parenting) and the bone each rides with:
/// (bone prefix, side suffix or "", bone ridden).
const RIDERS: &[(&str, &str, &str)] = &[
    ("DEF-pelvis", "", "DEF-spine"),
    ("DEF-coat", "", "DEF-spine"),
    ("DEF-shoulder", "", "DEF-spine.003"),
    ("DEF-breast", "", "DEF-spine.003"),
    ("DEF-weapon", "", "DEF-spine.003"),
    ("DEF-f_", ".L", "DEF-hand.L"),
    ("DEF-thumb", ".L", "DEF-hand.L"),
    ("DEF-f_", ".R", "DEF-hand.R"),
    ("DEF-thumb", ".R", "DEF-hand.R"),
];

#[derive(Clone, Copy)]
enum Drive {
    /// Carried by a body: its world transform relative to the body.
    Part(usize, Mat4),
    /// Rides another bone: its world transform relative to that bone's.
    Rider(usize, Mat4),
}

#[derive(Component)]
pub struct Ragdoll {
    bodies: Vec<Entity>,
    joints: Vec<Entity>,
    /// Rig node -> (part, the bone's world transform relative to the part's body at the start).
    driven: Vec<Option<Drive>>,
    blocker: usize,
    /// Bones in the order to compute them (a rider and what hangs off it after the bone it rides).
    order: Vec<usize>,
    /// Joint anchors in each body's frame (parent part, child part, anchor in parent, anchor in child): DXVIEW_RAGLOG.
    anchors: Vec<(usize, usize, Vec3, Vec3)>,
    life: f32,
    still: f32,
    muscles: Vec<Muscle>,
    /// Woken to be posed (Posable Bodies): no new blood pool when it settles again.
    woken: bool,
    /// Seconds the body still counts as held by the hand (Posable Bodies; grab_system renews it each frame):
    /// firmer joint damping and a speed limit while it lasts.
    held: f32,
    /// Taken in hand (Posable Bodies): the muscles stop holding the death pose, so the body hangs and drags limp
    /// and keeps the pose it's left in (they used to pull back toward the old pose, fighting the hand).
    limp: bool,
    /// Seconds of extra damping left after being let go (Posable Bodies): the body settles instead of bouncing.
    calm: f32,
}

/// Static colliders for the level, a cell at a time.
#[derive(Resource, Default)]
pub struct RagWorld {
    tris: HashMap<(i32, i32, i32), Vec<[Vec3; 3]>>,
    built: bool,
    spawned: HashMap<(i32, i32, i32), Entity>,
    /// Decorations (by blocker) and mover pieces (by mesh entity) given a collider already.
    extra: std::collections::HashSet<(u8, u64)>,
}

/// A collider that copies a mover piece's place each frame (doors swing; the ragdoll mustn't fall through one).
#[derive(Component)]
pub struct RagMover(pub Entity);

fn cell_of(p: Vec3) -> (i32, i32, i32) {
    ((p.x / CELL).floor() as i32, (p.y / CELL).floor() as i32, (p.z / CELL).floor() as i32)
}

impl RagWorld {
    fn build(&mut self, lvl: &dx_level::Level) {
        self.built = true;
        for b in lvl.batches.iter().filter(|b| {
            !b.sky && matches!(b.class, dx_level::SurfaceClass::Opaque | dx_level::SurfaceClass::Masked)
        }) {
            for t in b.indices.chunks_exact(3) {
                let p = [0, 1, 2].map(|k| Vec3::from(b.positions[t[k] as usize]));
                if (p[1] - p[0]).cross(p[2] - p[0]).length_squared() < 1e-10 {
                    continue;
                }
                // Into every cell its bounds touch.
                let lo = p[0].min(p[1]).min(p[2]);
                let hi = p[0].max(p[1]).max(p[2]);
                let (a, z) = (cell_of(lo), cell_of(hi));
                for x in a.0..=z.0 {
                    for y in a.1..=z.1 {
                        for w in a.2..=z.2 {
                            self.tris.entry((x, y, w)).or_default().push(p);
                        }
                    }
                }
            }
        }
    }

    /// Static colliders for every cell within `r` metres of `p`.
    fn ensure(&mut self, commands: &mut Commands, p: Vec3, r: f32) {
        let (a, z) = (cell_of(p - Vec3::splat(r)), cell_of(p + Vec3::splat(r)));
        for x in a.0..=z.0 {
            for y in a.1..=z.1 {
                for w in a.2..=z.2 {
                    let c = (x, y, w);
                    if self.spawned.contains_key(&c) {
                        continue;
                    }
                    let Some(t) = self.tris.get(&c) else { continue };
                    let verts: Vec<Vec3> = t.iter().flatten().copied().collect();
                    let idx: Vec<[u32; 3]> = (0..t.len() as u32).map(|i| [i * 3, i * 3 + 1, i * 3 + 2]).collect();
                    let e = commands
                        .spawn((
                            RigidBody::Static,
                            Collider::trimesh(verts, idx),
                            CollisionLayers::new(LAYER_WORLD, LAYER_RAG),
                            Friction::new(0.9),
                            Transform::default(),
                        ))
                        .id();
                    self.spawned.insert(c, e);
                }
            }
        }
    }
}

fn affine(m: &Mat4) -> Transform {
    Transform::from_matrix(*m)
}

/// World transforms of every rig node from the bones' current local transforms.
fn globals(s: &SkelBody, root: Mat4, local: impl Fn(usize) -> Mat4) -> Vec<Mat4> {
    let rig = s.rig;
    let mut g: Vec<Mat4> = Vec::with_capacity(rig.names.len());
    for i in 0..rig.names.len() {
        let parent = rig.parent[i].map_or(root, |p| g[p]);
        g.push(parent * local(i));
    }
    g
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn start_system(
    mut commands: Commands,
    level: Res<crate::LevelRes>,
    mut world: ResMut<RagWorld>,
    mut pawns: Query<(Entity, Option<&crate::ai::Npc>, Option<&PlayerBody>, &mut SkelBody), Without<Ragdoll>>,
    gts: Query<&GlobalTransform>,
    tfs: Query<&Transform>,
    mut map_gen: Local<u64>,
    blockers: Res<crate::actors::Blockers>,
    movers: Option<Res<crate::movers::Movers>>,
    kids: Query<&Children>,
    mover_meshes: Query<(&Mesh3d, &GlobalTransform)>,
    mesh_assets: Res<Assets<Mesh>>,
    active: Query<(), With<Ragdoll>>,
    player: Option<Res<crate::Player>>,
    pawn_ents: Query<(), With<crate::ai::Npc>>,
) {
    if crate::loader::new_map(&mut map_gen) {
        *world = RagWorld::default();
        reset_spots();
    }
    let mut deaths: Vec<(Death, bool)> = DEATHS.lock().map(|mut g| std::mem::take(&mut *g)).unwrap_or_default().into_iter().map(|d| (d, false)).collect();
    // Posable Bodies: a body at rest woken for posing - the pose it lies in, no push.
    let wakes: Vec<usize> = WAKES.lock().map(|mut g| std::mem::take(&mut *g)).unwrap_or_default();
    deaths.extend(wakes.into_iter().map(|b| (Death { blocker: b, hit: DVec3::ZERO, from: DVec3::ZERO, damage: 0.0, vel: DVec3::ZERO }, true)));
    if deaths.is_empty() || !enabled() {
        return;
    }
    let _prof = crate::prof::scope("ragdoll::start_system");
    if !world.built {
        world.build(&level.0);
    }
    // At most MAX_ACTIVE bodies simulate at once, and only near the player: the mission script killing every
    // terrorist on the island at once (Mission01 StatueMissionComplete) started ~28 ragdolls together and the game
    // ran at 4 fps until they settled. The rest play their death animation.
    let mut live = active.iter().count();
    let me = player.as_ref().map(|p| p.body.location);
    for (d, woken) in deaths {
        if d.blocker != PLAYER && !woken {
            let near = match (me, blockers.list.get(d.blocker)) {
                (Some(p), Some(c)) => c.center.distance(p) < FAR_UNITS,
                _ => true,
            };
            if !near || live >= MAX_ACTIVE {
                continue;
            }
        }
        live += 1;
        let Some((_e, _, _, mut s)) = pawns
            .iter_mut()
            .find(|(_, n, pb, _)| n.is_some_and(|n| n.blocker == d.blocker) || (pb.is_some() && d.blocker == PLAYER))
        else {
            continue;
        };
        let e = _e;
        let Ok(root_g) = gts.get(s.root) else { continue };
        // The pose on screen, as world transforms.
        let root = root_g.to_matrix();
        let nodes = s.nodes.clone();
        let g = globals(&s, root, |i| tfs.get(nodes[i]).map_or(Mat4::IDENTITY, |t| t.to_matrix()));
        let idx = |name: &str| s.rig.names.iter().position(|n| n == name);
        // Bodies.
        let push_dir = {
            let v = d.hit - d.from;
            let v = if v.length_squared() > 1e-6 { v.normalize() } else { DVec3::X };
            Vec3::new(v.x as f32, v.z as f32, v.y as f32)
        };
        let hit = Vec3::from(dx_level::ue_to_bevy(d.hit.as_vec3().to_array()));
        let run = Vec3::new(d.vel.x as f32, d.vel.z as f32, d.vel.y as f32) * dx_level::METERS_PER_UNIT;
        let kick = if woken { 0.0 } else { (d.damage * 0.12).clamp(1.5, 7.0) };
        // The body's left-to-right axis (hips, else shoulders): the hinges' axis.
        let lr = |a: &str, b: &str| Some(g[idx(b)?].w_axis.truncate() - g[idx(a)?].w_axis.truncate()).filter(|v| v.length_squared() > 1e-6);
        let right = lr("DEF-thigh.L", "DEF-thigh.R").or_else(|| lr("DEF-upper_arm.L", "DEF-upper_arm.R")).unwrap_or(Vec3::X).normalize();
        let mut bodies: Vec<Entity> = Vec::new();
        let mut body_w: Vec<Mat4> = Vec::new();
        let mut ok = true;
        // Which part the shot hit: the one whose segment passes nearest.
        let mut segs: Vec<(Vec3, Vec3)> = Vec::new();
        for p in PARTS {
            let (Some(a), Some(b)) = (idx(p.bone), idx(p.tail)) else {
                ok = false;
                break;
            };
            let ha = g[a].w_axis.truncate();
            let mut hb = g[b].w_axis.truncate();
            hb += (hb - ha) * p.extend;
            segs.push((ha, hb));
        }
        if !ok {
            continue;
        }
        let near = segs
            .iter()
            .enumerate()
            .map(|(i, (a, b))| {
                let ab = *b - *a;
                let t = ((hit - *a).dot(ab) / ab.length_squared().max(1e-6)).clamp(0.0, 1.0);
                (i, (*a + ab * t).distance_squared(hit))
            })
            .min_by(|x, y| x.1.total_cmp(&y.1))
            .map_or(1, |x| x.0);
        world.ensure(&mut commands, segs[0].0, 6.0);
        // Things in the world besides the map: decorations (their collision cylinders) and movers (doors, lifts:
        // their pieces' meshes, following them as they move).
        let c0 = segs[0].0;
        for (bi, c) in blockers.list.iter().enumerate() {
            if c.radius <= 2.0 || world.extra.contains(&(0, bi as u64)) {
                continue;
            }
            // Decorations only: pawns (they move) and their bodies (a carcass doesn't block) are no walls. A body
            // woken to be posed was built inside a fixed cylinder of its own carcass and thrashed for ever after it
            // was let go - and could not be taken hold of again.
            let Some(&de) = blockers.deco.get(&bi) else { continue };
            if pawn_ents.contains(de) {
                continue;
            }
            let at = Vec3::from(dx_level::ue_to_bevy([c.center.x as f32, c.center.y as f32, c.center.z as f32]));
            if at.distance(c0) > 6.0 {
                continue;
            }
            world.extra.insert((0, bi as u64));
            let m = dx_level::METERS_PER_UNIT;
            commands.spawn((
                RigidBody::Static,
                Collider::cylinder(c.radius as f32 * m, c.height as f32 * 2.0 * m),
                CollisionLayers::new(LAYER_WORLD, LAYER_RAG),
                Friction::new(0.9),
                Transform::from_translation(at),
            ));
        }
        if let Some(mv) = movers.as_ref() {
            for root in &mv.entities {
                let Ok(ch) = kids.get(*root) else { continue };
                for c in ch.iter() {
                    let Ok((mh, gt)) = mover_meshes.get(c) else { continue };
                    if world.extra.contains(&(1, c.to_bits())) || gt.translation().distance(c0) > 12.0 {
                        continue;
                    }
                    let Some(col) = mesh_assets.get(&mh.0).and_then(mesh_trimesh) else { continue };
                    world.extra.insert((1, c.to_bits()));
                    commands.spawn((
                        RigidBody::Kinematic,
                        col,
                        CollisionLayers::new(LAYER_WORLD, LAYER_RAG),
                        Friction::new(0.9),
                        gt.compute_transform(),
                        RagMover(c),
                    ));
                }
            }
        }
        for (i, p) in PARTS.iter().enumerate() {
            let (a, b) = segs[i];
            let len = a.distance(b).max(0.02);
            let axis = (b - a) / len;
            let rot = Quat::from_rotation_arc(Vec3::Y, axis);
            let mid = (a + b) * 0.5;
            let w = Mat4::from_rotation_translation(rot, mid);
            // The shot carries the whole body a little, the part hit most and its neighbours more; a hit above the
            // hips tips the body over away from the shooter (the legs get a touch the other way), a hit in the legs
            // sweeps them out from under it.
            let mut v = run + push_dir * kick * 0.3;
            if i == near {
                v += push_dir * kick * 0.8;
            } else if PARTS[near].parent == Some(i) || p.parent == Some(near) {
                v += push_dir * kick * 0.45;
            }
            let upper_hit = near <= 6;
            let is_leg = i >= 7;
            if upper_hit && !is_leg && i != 0 {
                v += push_dir * kick * 0.25;
            } else if upper_hit && is_leg {
                v -= push_dir * kick * 0.12;
            } else if !upper_hit && !is_leg && i != 0 {
                v -= push_dir * kick * 0.1;
            }
            let (across, along) = part_inertia(p.mass, p.radius * 1.2, len);
            let body = commands
                .spawn((
                    RigidBody::Dynamic,
                    // A little fatter than the bones (the clothes and flesh round them): the drawn body stays out of
                    // walls and floors, not just its skeleton.
                    Collider::capsule(p.radius * 1.2, (len - 2.4 * p.radius).max(0.01)),
                    // Real segment masses (the volume of a capsule made a head as heavy as a chest and the hands
                    // feather-light, so limbs whipped about the trunk), the bone along local Y.
                    Mass(p.mass),
                    AngularInertia::new(Vec3::new(across, along, across)),
                    CollisionLayers::new(LAYER_RAG, LAYER_WORLD),
                    // Swept collision: a fast limb can't tunnel through a thin floor or wall between two steps.
                    SweptCcd::default(),
                    Friction::new(0.8),
                    Restitution::new(0.0),
                    LinearDamping(0.12),
                    // (The joints' own damping and the muscles do most of the calming now: a high damping of every
                    // body's spin made the whole body fall as if through syrup.)
                    AngularDamping(1.0),
                    LinearVelocity(v),
                    TransformInterpolation,
                    Transform::from_translation(mid).with_rotation(rot),
                ))
                .id();
            bodies.push(body);
            body_w.push(w);
        }
        // Joints at each child part's start, the twist axis along the child.
        let mut joints = Vec::new();
        let mut anchors = Vec::new();
        for (i, p) in PARTS.iter().enumerate() {
            let Some(pi) = p.parent else { continue };
            let (a, b) = segs[i];
            anchors.push((pi, i, body_w[pi].inverse().transform_point3(a), body_w[i].inverse().transform_point3(a)));
            let child = (b - a).normalize_or(Vec3::NEG_Y);
            let j = match p.hinge {
                Some((lo, hi)) => {
                    // A hinge about the body's left-to-right axis (the basis's Z), its limits measured from the bend
                    // the pose already has (the joint starts at angle 0).
                    let (pa, pb) = segs[pi];
                    let parent_dir = (pb - pa).normalize_or(Vec3::NEG_Y);
                    // The hinge's own axis: square to the upper bone. The body's left-to-right line was only right
                    // for a leg straight under the hip - a thigh turned out or forward hinged the knee across its
                    // own plane, so shins swung sideways and twisted. A bent limb's axis is the one its pose shows
                    // (signed to the body's right); a straight one, the body's right made square to the bone.
                    let axis = {
                        let bent = parent_dir.cross(child);
                        let side = (right - parent_dir * right.dot(parent_dir)).normalize_or(right);
                        if bent.length() > 0.17 {
                            // Signed like the body's right, so the range (knees back, elbows forward) means the same.
                            let b = bent.normalize();
                            if b.dot(side) < 0.0 { -b } else { b }
                        } else {
                            side
                        }
                    };
                    let bend = parent_dir.cross(child).dot(axis).atan2(parent_dir.dot(child));
                    let y = (child - axis * child.dot(axis)).normalize_or(Vec3::Y);
                    let basis = Quat::from_mat3(&Mat3::from_cols(y.cross(axis), y, axis));
                    let (min, max) = ((lo - bend).min(0.0), (hi - bend).max(0.0));
                    commands
                        .spawn((
                            RevoluteJoint::new(bodies[pi], bodies[i])
                                .with_anchor(a)
                                .with_basis(basis)
                                .with_angle_limits(min, max),
                            JointCollisionDisabled,
                        ))
                        .id()
                }
                None => {
                    // The cone's middle: the limb's neutral direction in the parent's frame (along the parent's
                    // bone, the body's forward, out to this part's side). The parent's Y frame (frame1) points
                    // there; the child's (frame2) is the same frame swung onto its bone as it lies, so the joint
                    // starts with no twist and within the cone (widened if the pose is already outside it).
                    let (pa, pb) = segs[pi];
                    let up = (pb - pa).normalize_or(Vec3::Y);
                    let side = (right - up * right.dot(up)).normalize_or(right);
                    let fwd = up.cross(side).normalize_or(Vec3::NEG_Z);
                    let out = if p.bone.ends_with(".L") { -side } else { side };
                    let n = (up * p.neutral[0] + fwd * p.neutral[1] + out * p.neutral[2]).normalize_or(child);
                    let frame_n = {
                        let x = (side - n * side.dot(n)).normalize_or(Vec3::X);
                        Quat::from_mat3(&Mat3::from_cols(x, n, x.cross(n)))
                    };
                    let frame_c = Quat::from_rotation_arc(n, child) * frame_n;
                    let off = n.angle_between(child);
                    let cone = p.swing.max(off + 0.05);
                    let rp = Quat::from_mat4(&body_w[pi]);
                    let rc = Quat::from_mat4(&body_w[i]);
                    commands
                        .spawn((
                            SphericalJoint::new(bodies[pi], bodies[i])
                                .with_anchor(a)
                                .with_local_basis1(rp.inverse() * frame_n)
                                .with_local_basis2(rc.inverse() * frame_c)
                                .with_swing_limits(0.0, cone)
                                .with_twist_limits(-p.twist, p.twist),
                            JointCollisionDisabled,
                        ))
                        .id()
                }
            };
            joints.push(j);
        }
        // Which bones the bodies carry, and which ride other bones.
        let count = s.rig.names.len();
        let mut driven: Vec<Option<Drive>> = vec![None; count];
        for (pi, p) in PARTS.iter().enumerate() {
            if let Some(n) = idx(p.bone) {
                driven[n] = Some(Drive::Part(pi, body_w[pi].inverse() * g[n]));
            }
        }
        for (n, name) in s.rig.names.iter().enumerate() {
            if driven[n].is_some() || s.rig.parent[n].is_some_and(|p| p != 0) || s.rig.parent[n].is_none() {
                continue;
            }
            let side_ok = |sfx: &str| sfx.is_empty() || name.contains(sfx);
            if let Some(t) = RIDERS.iter().find(|(pre, sfx, _)| name.starts_with(pre) && side_ok(sfx)).and_then(|r| idx(r.2)) {
                driven[n] = Some(Drive::Rider(t, g[t].inverse() * g[n]));
            }
        }
        // Order: everything but the riders' subtrees, then those.
        let in_rider = |mut n: usize| loop {
            if matches!(driven[n], Some(Drive::Rider(..))) {
                break true;
            }
            match s.rig.parent[n] {
                Some(p) => n = p,
                None => break false,
            }
        };
        let mut order: Vec<usize> = (0..count).filter(|n| !in_rider(*n)).collect();
        order.extend((0..count).filter(|n| in_rider(*n)));
        s.ragdoll = true;
        if env_on!("DXVIEW_RAGLOG") {
            println!("RAGDOLL start blocker {} hit part {near} kick {kick:.1} run {run:?} hips {:?}", d.blocker, segs[0].0);
        }
        // Muscles: every joint holds the pose it died in for a moment, fading (see muscle_system). Woken bodies
        // are being posed by hand: limp (only the joints' damping).
        let muscles: Vec<Muscle> = {
            PARTS
                .iter()
                .enumerate()
                .filter_map(|(i, p)| {
                    let pi = p.parent?;
                    let rp = Quat::from_mat4(&body_w[pi]);
                    let rc = Quat::from_mat4(&body_w[i]);
                    let len = |k: usize| segs[k].0.distance(segs[k].1).max(0.02);
                    Some(Muscle {
                        parent: pi,
                        child: i,
                        rest: rp.inverse() * rc,
                        tone: p.tone,
                        gain: if woken { 0.0 } else { p.gain },
                        ip: part_inertia(PARTS[pi].mass, PARTS[pi].radius * 1.2, len(pi)).0,
                        ic: part_inertia(p.mass, p.radius * 1.2, len(i)).0,
                    })
                })
                .collect()
        };
        commands.entity(e).insert(Ragdoll { bodies, joints, driven, blocker: d.blocker, order, anchors, life: 0.0, still: 0.0, muscles, woken, held: 0.0, limp: woken, calm: 0.0 });
    }
}

/// The muscles of a falling body (after Euphoria's effectors as described for its reimplementations: a spring-damper
/// per joint driving it toward a target angle, its strength set by the behaviour). Ours has one behaviour, dying:
/// each joint pulls toward the pose the body had when hit, its strength fading away over the part's tone time (the
/// knees buckle first, the trunk and neck hold a little longer), so the body crumples instead of flopping as a
/// string of loose capsules. A damping of the joint's relative spin stays on, growing as the body comes to rest, so
/// limbs never whirl, shake or buzz against the floor. The correction is shared between the two bodies by their
/// inertia (what one gains the other loses): it never moves the body as a whole.
fn muscle_system(time: Res<Time>, mut q: Query<&mut Ragdoll>, mut bodies: Query<(&Rotation, &mut AngularVelocity)>) {
    let dt = time.delta_secs();
    if dt <= 0.0 {
        return;
    }
    for mut r in &mut q {
        r.held = (r.held - dt).max(0.0);
        // Damping of each joint's relative spin (1/s): calm while falling, firm as it settles, stiff at rest - and
        // firm while a hand holds it (a limb lifted by its end swung and whirled with the falling body's damping).
        let settle = ((r.life - 0.8) / 1.7).clamp(0.0, 1.0);
        let rest = if r.still > 0.15 { 4.0 } else { 0.0 };
        let held = if r.held > 0.0 { HELD_DAMPING } else { 0.0 };
        let base_d = 1.2 + 5.0 * settle * settle * (3.0 - 2.0 * settle) + rest + held;
        for m in &r.muscles {
            let (Some(&bp), Some(&bc)) = (r.bodies.get(m.parent), r.bodies.get(m.child)) else { continue };
            let Ok([(rp, wp), (rc, wc)]) = bodies.get_many([bp, bc]).map(|[a, b]| [(a.0.0, a.1.0), (b.0.0, b.1.0)]) else { continue };
            let tone = if r.limp { 0.0 } else { (-r.life / m.tone).exp() };
            let kp = m.gain * tone;
            let kd = (2.0 * kp.sqrt() + base_d).min(0.5 / dt);
            // The rotation that takes the child from where it is to the held pose, as an axis * angle (world).
            let want = rp * m.rest;
            let mut delta = want * rc.inverse();
            if delta.w < 0.0 {
                delta = -delta;
            }
            let (axis, angle) = delta.to_axis_angle();
            let err = if angle.is_finite() && axis.is_finite() { axis * angle } else { Vec3::ZERO };
            let acc = (err * kp - (wc - wp) * kd).clamp_length_max(250.0);
            let dv = acc * dt;
            let sum = (m.ip + m.ic).max(1e-6);
            if let Ok([(_, mut a), (_, mut b)]) = bodies.get_many_mut([bp, bc]) {
                a.0 -= dv * (m.ic / sum);
                b.0 += dv * (m.ip / sum);
            }
        }
    }
}

#[allow(clippy::type_complexity)]
pub fn drive_system(
    mut commands: Commands,
    time: Res<Time>,
    mut q: Query<(Entity, &SkelBody, &mut Ragdoll, Option<&crate::actors::Deco>)>,
    bodies: Query<(&Transform, &LinearVelocity)>,
    gts: Query<&GlobalTransform>,
    mut tfs: Query<&mut Transform, (Without<LinearVelocity>, Without<SkelBody>)>,
) {
    let dt = time.delta_secs();
    for (e, s, mut r, deco) in &mut q {
        let Ok(root_g) = gts.get(s.root) else { continue };
        let root = root_g.to_matrix();
        let mut w: Vec<Mat4> = Vec::with_capacity(r.bodies.len());
        let mut fastest = 0.0f32;
        for b in &r.bodies {
            let Ok((t, v)) = bodies.get(*b) else {
                w.push(Mat4::IDENTITY);
                continue;
            };
            w.push(t.to_matrix());
            fastest = fastest.max(v.0.length());
        }
        // World transforms, top down: a carried bone from its body, the rest from its parent.
        let rig = s.rig;
        let mut g: Vec<Mat4> = vec![Mat4::IDENTITY; rig.names.len()];
        for &i in &r.order {
            let parent = rig.parent[i].map_or(root, |p| g[p]);
            let set = match r.driven[i] {
                Some(Drive::Part(pi, off)) => Some(w[pi] * off),
                Some(Drive::Rider(t, off)) => Some(g[t] * off),
                None => None,
            };
            g[i] = match set {
                Some(gi) => {
                    if let Ok(mut t) = tfs.get_mut(s.nodes[i]) {
                        *t = affine(&(parent.inverse() * gi));
                    }
                    gi
                }
                None => parent * tfs.get(s.nodes[i]).map_or(Mat4::IDENTITY, |t| t.to_matrix()),
            };
        }
        // DXVIEW_RAGPARTS=1: every part moving faster than 3 m/s, with its height (Bevy y) and speed.
        if env_on!("DXVIEW_RAGPARTS") && fastest > 3.0 && (r.life * 8.0).floor() != ((r.life + dt) * 8.0).floor() {
            let line: Vec<String> = r
                .bodies
                .iter()
                .enumerate()
                .filter_map(|(i, b)| bodies.get(*b).ok().filter(|(_, v)| v.0.length() > 3.0).map(|(t, v)| format!("{}:{:.2}@y{:.2}", PARTS[i].bone, v.0.length(), t.translation.y)))
                .collect();
            println!("RAGPARTS t {:.2} held {:.2} {}", r.life, r.held, line.join(" "));
        }
        r.life += dt;
        r.still = if fastest < STILL_SPEED { r.still + dt } else { 0.0 };
        // Where the body lies now (the hips), for Use: its carcass stays where the pawn fell.
        if let (Some(h), Some(d)) = (w.first(), deco) {
            let p = dx_level::bevy_to_ue(h.w_axis.truncate().to_array());
            note_spot(r.blocker, DVec3::new(p[0] as f64, p[1] as f64, p[2] as f64), d.body.location);
        }
        if env_on!("DXVIEW_RAGLOG") && (r.life * 4.0).floor() != ((r.life - dt) * 4.0).floor() {
            let sep = r
                .anchors
                .iter()
                .map(|(a, b, la, lb)| (*b, w[*a].transform_point3(*la).distance(w[*b].transform_point3(*lb))))
                .fold((0, 0.0f32), |m, x| if x.1 > m.1 { x } else { m });
            println!("RAGDOLL t {:.2} fastest {fastest:.2} hips {:?} worst joint gap {sep:?}", r.life, w.first().map(|m| m.w_axis.truncate()));
        }
        if r.life > MAX_LIFE || r.still > STILL_FOR {
            // Lying still: the pose stays, the physics goes; the blood pools where the chest lies.
            if let Some(c) = w.get(1).filter(|_| !r.woken) {
                let p = dx_level::bevy_to_ue(c.w_axis.truncate().to_array());
                crate::gore::rested(r.blocker, DVec3::new(p[0] as f64, p[1] as f64, p[2] as f64));
            }
            for b in r.bodies.drain(..) {
                commands.entity(b).despawn();
            }
            for j in r.joints.drain(..) {
                commands.entity(j).despawn();
            }
            commands.entity(e).remove::<Ragdoll>();
        }
    }
}

/// JC dies on his rebuilt body (Skeletal Characters + Ragdolls, and a body for his mesh / outfit): a body with the
/// textures his mirror / third-person body wears, where he stood, in the pose he was in, then a ragdoll the next
/// frame (the bones exist by then), pushed back from the view as death.rs's DeathBack would fall.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn player_body_system(
    mut commands: Commands,
    time: Res<Time>,
    mut ph: ResMut<crate::ai::PlayerHealth>,
    player: Res<crate::Player>,
    level: Res<crate::LevelRes>,
    mirror: Res<crate::mirror::MirrorBodyRes>,
    mut bp: crate::skeletal::BuildParams,
    mut bodies: Query<&mut SkelBody, (With<PlayerBody>, Without<crate::skeletal::MirrorSkel>)>,
    live: Query<&SkelBody, (With<crate::skeletal::MirrorSkel>, Without<PlayerBody>)>,
    gts: Query<&GlobalTransform>,
    cam: Query<&GlobalTransform, (With<crate::FlyCam>, Without<crate::SkyCam>)>,
    mut st: Local<Option<(Entity, u32, Vec3)>>,
    mut map_gen: Local<u64>,
) {
    if crate::loader::new_map(&mut map_gen) {
        *st = None;
    }
    // Developer aid: DXVIEW_DIE_AT=<secs> kills JC that long into the run (ragdoll tests).
    if !ph.dead {
        if let Some(at) = env_val!("DXVIEW_DIE_AT").map(str::to_owned).and_then(|v| v.parse::<f32>().ok()) {
            if time.elapsed_secs() > at && time.elapsed_secs() - time.delta_secs() <= at {
                ph.damage(1000.0, "Shot", DVec3::ZERO);
            }
        }
    }
    if !ph.dead {
        if let Some((root, ..)) = st.take() {
            commands.entity(root).despawn();
        }
        PLAYER_ON.store(false, std::sync::atomic::Ordering::Relaxed);
        return;
    }
    if let Some((root, frames, fwd)) = st.as_mut() {
        *frames += 1;
        if *frames == 2 {
            let loc = player.body.location;
            let f = DVec3::new(fwd.x as f64, fwd.z as f64, fwd.y as f64);
            request(Death {
                blocker: PLAYER,
                hit: loc + DVec3::new(0.0, 0.0, 20.0),
                from: loc + DVec3::new(0.0, 0.0, 20.0) + f * 200.0,
                damage: 25.0,
                vel: player.body.velocity,
            });
        }
        if let (Ok(mut s), Ok(g)) = (bodies.get_mut(*root), gts.get(*root)) {
            let ue = dx_level::bevy_to_ue(g.translation().to_array());
            bp.relight(&mut s, &level.0, ue, time.delta_secs());
        }
        return;
    }
    if !enabled() {
        return;
    }
    let Some(b) = mirror.0.as_ref() else { return };
    let Some(body) = crate::skeletal::body_for(&crate::travel::jc_mesh()) else { return };
    let fwd = cam.iter().next().map_or(Vec3::NEG_Z, |t| t.forward().as_vec3());
    let flat = Vec3::new(fwd.x, 0.0, fwd.z).normalize_or(Vec3::NEG_Z);
    // The mirror body stands where JC does; face it the way he looked.
    let loc = player.body.location;
    let yaw = (flat.z as f64).atan2(flat.x as f64);
    let m = dx_level::actors::rotator_to_bevy_mat3([0, (yaw / std::f64::consts::TAU * 65536.0) as i32, 0]);
    let root = commands
        .spawn((
            Transform::from_translation(Vec3::from(dx_level::ue_to_bevy(loc.as_vec3().to_array())))
                .with_rotation(Quat::from_mat3(&Mat3::from_cols(Vec3::from(m[0]), Vec3::from(m[1]), Vec3::from(m[2])))),
            Visibility::default(),
        ))
        .id();
    let Some(mut s) = bp.build_from_mirror_world(&mut commands, b, body, root) else {
        commands.entity(root).despawn();
        return;
    };
    // The pose he had (his live rebuilt body), else his idle.
    if let Some(l) = live.iter().next().filter(|l| l.pose.len() == s.pose.len()) {
        s.pose.clone_from(&l.pose);
    } else if let Some(q) = b.mesh.seqs.iter().find(|q| q.name.eq_ignore_ascii_case("BreatheLight")) {
        crate::skeletal::advance_pub(&mut s, "BreatheLight", q.start_frame.max(0) as usize, q.num_frames.max(1) as usize, 0.0, true, 0.0);
    }
    for (i, n) in s.nodes.iter().enumerate() {
        let p = s.pose[i];
        commands.entity(*n).insert(Transform { translation: p.t, rotation: p.r, scale: p.s });
    }
    commands.entity(root).insert((s, PlayerBody));
    *st = Some((root, 0, flat));
    PLAYER_ON.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// Mover pieces' colliders follow the pieces (a door swinging shut pushes a body; one opening lets it through).
fn follow_movers_system(mut q: Query<(&RagMover, &mut Transform)>, gts: Query<&GlobalTransform, Without<RagMover>>) {
    for (m, mut tf) in &mut q {
        if let Ok(g) = gts.get(m.0) {
            let want = g.compute_transform();
            if *tf != want {
                *tf = want;
            }
        }
    }
}

/// A triangle-mesh collider from a mesh's positions and indices.
fn mesh_trimesh(m: &Mesh) -> Option<Collider> {
    let Some(bevy::mesh::VertexAttributeValues::Float32x3(p)) = m.attribute(Mesh::ATTRIBUTE_POSITION) else { return None };
    let idx: Vec<u32> = match m.indices()? {
        bevy::mesh::Indices::U32(v) => v.clone(),
        bevy::mesh::Indices::U16(v) => v.iter().map(|&i| i as u32).collect(),
    };
    if idx.len() < 3 {
        return None;
    }
    let verts: Vec<Vec3> = p.iter().map(|v| Vec3::from(*v)).collect();
    let tris: Vec<[u32; 3]> = idx.chunks_exact(3).map(|t| [t[0], t[1], t[2]]).collect();
    Some(Collider::trimesh(verts, tris))
}

/// Posable Bodies (see the module notes).
pub fn posable_on() -> bool {
    setting!("PosableBodies") > 0.5 && enabled()
}

/// How far the hand reaches for a limb (Unreal units: MaxFrobDistance), the hold distance range (metres), how hard
/// the part is pulled toward the hold point (1/s) and its fastest (m/s).
const GRAB_REACH: f64 = 112.0;
const HOLD_NEAR: f32 = 0.7;
const HOLD_FAR: f32 = 1.4;
const PULL_MAX: f32 = 7.0;
/// The hand holds the part on a damped spring, not a rigid pin: stiffness (N/m) and damping. A rigid pin on a
/// kinematic hand (infinite mass) fought the floor and the joint limits with unlimited force when a limb was held a
/// little off the ground, and the body jumped and jittered. Stiff enough to lift a whole 75 kg body by one limb with
/// about 12 cm of give.
const GRAB_STIFFNESS: f32 = 12000.0;
const GRAB_DAMPING: f32 = 6.0;
/// While held: extra joint spin damping (1/s) and the fastest any of its parts moves (m/s) and spins (rad/s).
const HELD_DAMPING: f32 = 5.0;
const HELD_SPEED: f32 = 5.0;
const HELD_SPIN: f32 = 14.0;
/// Let go when the part has been this far (m) from the hand this long (s): caught on something.
const STUCK_DIST: f32 = 0.6;
const STUCK_SECS: f32 = 0.8;

/// The limb in hand: the body (SkelBody entity), the part (PARTS index), where on its segment it was taken (0 at the
/// joint .. 1 at the far end) and the segment's length (m), the hold distance (m), seconds it's been stuck.
struct Grab {
    body: Entity,
    /// Where the hold point was last frame (smoothed).
    smooth: Option<Vec3>,
    part: usize,
    along: f32,
    len: f32,
    dist: f32,
    stuck: f32,
    /// The kinematic hand and the joint pinning the part to it (made once the body's physics is up).
    hand: Option<(Entity, Entity)>,
    /// Where the hand should be (Bevy metres), set each frame from the view; hand_system moves it there in the
    /// physics step.
    target: Option<Vec3>,
}

/// Posable Bodies: the hand holding a limb.
#[derive(Component)]
struct GrabHand;

/// Let go: the hand and its joint go (the body falls and settles in the new pose).
fn release(commands: &mut Commands, g: &mut Grab) {
    if let Some((h, j)) = g.hand.take() {
        commands.entity(j).try_despawn();
        commands.entity(h).try_despawn();
    }
}

static GRAB: Mutex<Option<Grab>> = Mutex::new(None);
/// pickups.rs found nothing (left) on a ragdolled body: take hold of it (by pawn blocker) instead of the classic
/// pickup.
static GRAB_REQ: Mutex<Option<usize>> = Mutex::new(None);
/// Pawn blockers whose bodies are ragdolls now (Use drags them).
static RAGDOLLED: Mutex<Vec<usize>> = Mutex::new(Vec::new());
static DRAGGING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// pickups.rs: this pawn's body is a ragdoll (Posable Bodies drags it instead of picking it up).
pub fn is_ragdolled(blocker: usize) -> bool {
    posable_on() && RAGDOLLED.lock().is_ok_and(|v| v.contains(&blocker))
}

/// pickups.rs: take hold of this body (the part under the crosshair) next frame.
pub fn request_grab(blocker: usize) {
    if let Ok(mut g) = GRAB_REQ.lock() {
        *g = Some(blocker);
    }
}

/// A body is being dragged (the player is slowed, nothing else comes to hand).
pub fn dragging() -> bool {
    DRAGGING.load(std::sync::atomic::Ordering::Relaxed)
}

/// Mouse wheel: the hold distance changes by this much a notch (m); the hold point never rises above this much over
/// the player's feet (m) - a body is dragged, not hoisted.
const HOLD_STEP: f32 = 0.12;
const LIFT_MAX: f32 = 1.05;
/// A shove (Fire): speed given to the held part and the rest (m/s).
const SHOVE: f32 = 4.5;
const SHOVE_REST: f32 = 2.0;
/// While dragged: the parts' own damping (calmer than falling).
const HELD_LIN_DAMP: f32 = 1.2;
const HELD_ANG_DAMP: f32 = 3.0;
/// After being let go: the held damping stays this long (s), so the body settles where it's put.
const CALM_SECS: f32 = 1.5;

fn set_held_damping(commands: &mut Commands, bodies: &[Entity], held: bool) {
    for b in bodies {
        if let Ok(mut e) = commands.get_entity(*b) {
            if held {
                e.insert((LinearDamping(HELD_LIN_DAMP), AngularDamping(HELD_ANG_DAMP)));
            } else {
                e.insert((LinearDamping(0.12), AngularDamping(1.0)));
            }
        }
    }
}
/// The Use press this frame was taken by grabbing or letting go (carry.rs, so nothing else frobs with it).
static CONSUMED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// carry.rs: this frame's Use was taken by a limb grab / release.
pub fn use_consumed() -> bool {
    CONSUMED.load(std::sync::atomic::Ordering::Relaxed)
}

/// The parts' segments on the body as drawn (Bevy metres), PARTS order.
fn part_segments(s: &SkelBody, gts: &Query<&GlobalTransform>) -> Option<Vec<(Vec3, Vec3)>> {
    let idx = |name: &str| s.rig.names.iter().position(|n| n == name);
    let at = |i: usize| gts.get(*s.nodes.get(i)?).ok().map(|g| g.translation());
    PARTS
        .iter()
        .map(|p| {
            let a = at(idx(p.bone)?)?;
            let mut b = at(idx(p.tail)?)?;
            b += (b - a) * p.extend;
            Some((a, b))
        })
        .collect()
}

/// Closest approach of the ray `o + d t` (d unit) to the segment a..b: (ray t, segment fraction, distance).
fn ray_segment(o: Vec3, d: Vec3, a: Vec3, b: Vec3) -> (f32, f32, f32) {
    let u = b - a;
    let w = a - o;
    let (aa, bb, cc, dd, ee) = (u.dot(u).max(1e-8), u.dot(d), d.dot(d), u.dot(w), d.dot(w));
    let den = aa * cc - bb * bb;
    let mut sc = if den.abs() > 1e-8 { ((bb * ee - cc * dd) / den).clamp(0.0, 1.0) } else { 0.0 };
    let mut tc = (bb * sc + ee) / cc;
    if tc < 0.0 {
        tc = 0.0;
        sc = (-dd / aa).clamp(0.0, 1.0);
    }
    let p = o + d * tc;
    let q = a + u * sc;
    (tc, sc, p.distance(q))
}

/// Posable Bodies: Use on a ragdolled body's limb takes hold of it (or Use again lets go), and the part in hand is
/// pulled toward the point in front of the view.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn grab_system(
    mut commands: Commands,
    time: Res<Time>,
    mouse: Res<ButtonInput<MouseButton>>,
    frob_req: Res<crate::pickups::FrobRequest>,
    cursor: Single<&bevy::window::CursorOptions>,
    cam: Single<&Transform, (With<crate::FlyCam>, Without<crate::SkyCam>)>,
    level: Res<crate::LevelRes>,
    ph: Res<crate::ai::PlayerHealth>,
    (mut weapons, mut hud, scroll, player): (
        ResMut<crate::weapons::Weapons>,
        ResMut<crate::movers::HudMessage>,
        Res<bevy::input::mouse::AccumulatedMouseScroll>,
        Res<crate::Player>,
    ),
    carrying: Res<crate::carry::Carrying>,
    mut world: ResMut<RagWorld>,
    mut skels: Query<(Entity, &SkelBody, Option<&crate::ai::Npc>, Option<&mut Ragdoll>), Without<PlayerBody>>,
    gts: Query<&GlobalTransform>,
    mut parts: Query<(&Transform, &mut LinearVelocity), (With<RigidBody>, Without<crate::FlyCam>, Without<GrabHand>)>,
    mut hands: Query<(&Transform, &mut LinearVelocity), (With<GrabHand>, Without<crate::FlyCam>)>,
) {
    CONSUMED.store(false, std::sync::atomic::Ordering::Relaxed);
    if let Ok(mut v) = RAGDOLLED.lock() {
        v.clear();
        for (_, s, npc, _) in &skels {
            if let (true, Some(n)) = (s.ragdoll, npc) {
                v.push(n.blocker);
            }
        }
    }
    let held_body = GRAB.lock().ok().and_then(|g| g.as_ref().map(|g| g.body));
    for (e, _, _, r) in &mut skels {
        if let Some(mut r) = r {
            if r.calm > 0.0 && Some(e) != held_body {
                r.calm -= time.delta_secs();
                if r.calm <= 0.0 {
                    r.calm = 0.0;
                    set_held_damping(&mut commands, &r.bodies, false);
                }
            }
        }
    }
    let Ok(mut grab) = GRAB.lock() else { return };
    DRAGGING.store(grab.as_ref().is_some_and(|g| g.hand.is_some()), std::sync::atomic::Ordering::Relaxed);
    let fire_pressed = mouse.just_pressed(MouseButton::Left);
    // (DXVIEW_GRABTEST: the test presses Use without the mouse captured.)
    let locked = cursor.grab_mode == bevy::window::CursorGrabMode::Locked || env_on!("DXVIEW_GRABTEST");
    let use_pressed = locked && (mouse.just_pressed(MouseButton::Right) || frob_req.0);
    let screens = crate::menus::open() || crate::inventory_screen::screen_open() || crate::computers::open();
    let consume = || CONSUMED.store(true, std::sync::atomic::Ordering::Relaxed);
    let eye_b = cam.translation;
    let e = dx_level::bevy_to_ue(eye_b.to_array());
    let eye = DVec3::new(e[0] as f64, e[1] as f64, e[2] as f64);
    let f = cam.forward().as_vec3();
    let fw = DVec3::new(f.x as f64, f.z as f64, f.y as f64).normalize_or_zero();
    // Third person: toward what the crosshair is on.
    let fw = crate::thirdperson::aim_dir(&level.0, eye, fw);
    let dir_b = Vec3::new(fw.x as f32, fw.z as f32, fw.y as f32).normalize_or(f);
    if let Some(g) = grab.as_mut() {
        let gone = !posable_on() || ph.dead || screens || weapons.corpse.is_some() || skels.get(g.body).is_err();
        let shove = locked && fire_pressed && g.hand.is_some();
        if use_pressed || gone || shove {
            if use_pressed {
                consume();
            }
            if let Ok((_, _, _, Some(mut r))) = skels.get_mut(g.body) {
                // Calmer for a while after (a shove is let fly at once).
                if shove {
                    set_held_damping(&mut commands, &r.bodies, false);
                } else {
                    r.calm = CALM_SECS;
                }
                // Fire: a shove along the view (a little up), hardest on the part in hand.
                if shove {
                    for (i, b) in r.bodies.iter().enumerate() {
                        if let Ok((_, mut v)) = parts.get_mut(*b) {
                            let k = if i == g.part { SHOVE } else { SHOVE_REST };
                            v.0 += (dir_b + Vec3::Y * 0.25).normalize_or(dir_b) * k;
                        }
                    }
                    crate::sound::play_player("DeusExSounds.Generic.BodyThud", 0.6, 0.0);
                }
            }
            release(&mut commands, g);
            *grab = None;
            DRAGGING.store(false, std::sync::atomic::Ordering::Relaxed);
            return;
        }
        // (A body just woken has its physics from the next frame.)
        let Ok((_, _, _, Some(mut r))) = skels.get_mut(g.body) else { return };
        let Some(&b) = r.bodies.get(g.part) else { return };
        let Ok((tf, _)) = parts.get(b) else { return };
        let local = Vec3::Y * ((g.along - 0.5) * g.len);
        let anchor = tf.translation + tf.rotation * local;
        // The hand: a kinematic body holding the part where it was taken on a damped spring, starting there (no
        // jump).
        let Some((hand, _)) = g.hand else {
            let hand = commands.spawn((RigidBody::Kinematic, GrabHand, LinearVelocity::ZERO, Transform::from_translation(anchor))).id();
            let joint = commands
                .spawn((
                    SphericalJoint::new(hand, b).with_local_anchor1(Vec3::ZERO).with_local_anchor2(local).with_point_compliance(1.0 / GRAB_STIFFNESS),
                    JointDamping { linear: GRAB_DAMPING, angular: 0.0 },
                    JointCollisionDisabled,
                ))
                .id();
            g.hand = Some((hand, joint));
            r.limp = true;
            set_held_damping(&mut commands, &r.bodies, true);
            // Hands full: whatever was in them is put away while the body is dragged.
            crate::weapons::put_away(&mut weapons);
            hud.text = "Dragging: Use lets go, Fire shoves, mouse wheel nearer / further".into();
            hud.time_left = 3.0;
            return;
        };
        let Ok((htf, _)) = hands.get_mut(hand) else { return };
        // Mouse wheel: nearer / further.
        if scroll.delta.y != 0.0 {
            g.dist = (g.dist + scroll.delta.y.signum() * HOLD_STEP).clamp(HOLD_NEAR, HOLD_FAR);
        }
        // The hold point, short of a wall in between (hand_system moves the hand there in the physics step), never
        // higher than LIFT_MAX over the player's feet - looking up doesn't hoist the body - and eased toward from
        // where it was (the view's small jitters don't shake the body).
        let want = eye + fw * (g.dist / dx_level::METERS_PER_UNIT) as f64;
        let h = level.0.collision.trace(eye, want, DVec3::splat(4.0));
        let mut target = eye_b + dir_b * g.dist * h.fraction.clamp(0.0, 1.0) as f32;
        let feet = player.body.location - DVec3::Z * player.params.height;
        let feet_y = dx_level::ue_to_bevy([feet.x as f32, feet.y as f32, feet.z as f32])[1];
        target.y = target.y.min(feet_y + LIFT_MAX);
        // ...and never pulled into the floor (a limb dragged under it popped out violently when let go).
        {
            let t = dx_level::bevy_to_ue(target.to_array());
            let t = DVec3::new(t[0] as f64, t[1] as f64, t[2] as f64);
            let h = level.0.collision.trace(t + DVec3::Z * 40.0, t - DVec3::Z * 200.0, DVec3::ZERO);
            if h.fraction < 1.0 {
                let floor = t.z + 40.0 - 240.0 * h.fraction;
                let min_y = dx_level::ue_to_bevy([t.x as f32, t.y as f32, (floor + 7.0) as f32])[1];
                target.y = target.y.max(min_y);
            }
        }
        let k = 1.0 - (-14.0 * time.delta_secs()).exp();
        let eased = g.smooth.map_or(target, |p| p + (target - p) * k);
        g.smooth = Some(eased);
        g.target = Some(eased);
        // Kept awake (not frozen) while held; its muscles stay off (limp).
        r.life = r.life.min(2.0);
        r.still = 0.0;
        r.held = 0.25;
        // The body caught on something: the part left behind the hand.
        let lag = htf.translation.distance(anchor);
        g.stuck = if lag > STUCK_DIST { g.stuck + time.delta_secs() } else { 0.0 };
        if env_on!("DXVIEW_RAGLOG") {
            println!("GRAB part {} hand {:.2} m from the hold point, part {lag:.2} m from the hand", g.part, target.distance(htf.translation));
        }
        world.ensure(&mut commands, anchor, 4.0);
        if g.stuck > STUCK_SECS {
            set_held_damping(&mut commands, &r.bodies, false);
            release(&mut commands, g);
            *grab = None;
        }
        return;
    }
    // pickups.rs found nothing (left) on a body this frame's Use searched: take hold of it now.
    let requested = GRAB_REQ.lock().ok().and_then(|mut g| g.take());
    if (!use_pressed && requested.is_none()) || !posable_on() || screens || ph.dead || weapons.corpse.is_some() || carrying.held.is_some() || crate::carry::carrying() {
        return;
    }
    // What the hand reaches first: the level, else a body's part along the view.
    let h = level.0.collision.trace(eye, eye + fw * GRAB_REACH, DVec3::ZERO);
    let reach_m = (GRAB_REACH * h.fraction.clamp(0.0, 1.0)) as f32 * dx_level::METERS_PER_UNIT;
    let mut best: Option<(f32, Entity, usize, f32, f32, Option<usize>, bool, bool)> = None;
    for (ent, s, npc, rag) in &skels {
        if !s.ragdoll {
            continue;
        }
        if requested.is_some() && npc.map(|n| n.blocker) != requested {
            continue;
        }
        // (Near enough by where the body lies now - its hips - not by its root, which stays where the pawn fell:
        // a body dragged a few metres away could never be taken hold of again.)
        let Some(segs) = part_segments(s, &gts) else { continue };
        if segs.first().is_none_or(|(a, _)| a.distance(eye_b) > reach_m + 2.5) {
            continue;
        }
        for (i, (a, b)) in segs.iter().enumerate() {
            let (t, along, d) = ray_segment(eye_b, dir_b, *a, *b);
            if t > reach_m || d > PARTS[i].radius * 1.3 + 0.03 {
                continue;
            }
            if best.as_ref().is_none_or(|x| t < x.0) {
                best = Some((t, ent, i, along, a.distance(*b), npc.map(|n| n.blocker), rag.is_some(), npc.is_none_or(|n| n.searched)));
            }
        }
    }
    // A body not searched yet: this Use searches it (pickups.rs), which asks for the grab when nothing's left on it.
    let Some((t, ent, part, along, len, blocker, live, searched)) = best else { return };
    if !searched && requested.is_none() {
        return;
    }
    if !live {
        let Some(bl) = blocker else { return };
        if let Ok(mut w) = WAKES.lock() {
            w.push(bl);
        }
    }
    consume();
    *grab = Some(Grab {
        body: ent,
        smooth: None,
        part,
        along,
        len: len.max(0.02),
        dist: t.clamp(HOLD_NEAR, HOLD_FAR),
        stuck: 0.0,
        hand: None,
        target: None,
    });
}

/// Posable Bodies: the hand goes to the hold point in the physics step itself (at most PULL_MAX), and the held body's
/// parts are kept from flying off. Moved by a velocity set once a frame, the kinematic hand went twice as far on
/// frames with two physics steps and not at all on frames with none - a jerk every few frames.
fn hand_system(
    time: Res<Time>,
    mut hands: Query<(&Position, &mut LinearVelocity), With<GrabHand>>,
    rags: Query<&Ragdoll>,
    mut parts: Query<(&mut LinearVelocity, &mut AngularVelocity), (With<RigidBody>, Without<GrabHand>)>,
) {
    let dt = time.delta_secs();
    if dt <= 0.0 {
        return;
    }
    let Ok(grab) = GRAB.lock() else { return };
    let Some(g) = grab.as_ref() else { return };
    if let (Some((hand, _)), Some(target)) = (g.hand, g.target) {
        if let Ok((pos, mut v)) = hands.get_mut(hand) {
            let want = (target - pos.0) / dt;
            v.0 = want.clamp_length_max(PULL_MAX);
        }
    }
    if let Ok(r) = rags.get(g.body) {
        for b in &r.bodies {
            if let Ok((mut lv, mut av)) = parts.get_mut(*b) {
                if lv.0.length() > HELD_SPEED {
                    lv.0 = lv.0.clamp_length_max(HELD_SPEED);
                }
                if av.0.length() > HELD_SPIN {
                    av.0 = av.0.clamp_length_max(HELD_SPIN);
                }
            }
        }
    }
}

/// Where each ragdolled body's hips lie now (Unreal units), by pawn blocker, and where its carcass was then: Use on
/// a body aims at the body as drawn (pickups.rs). Its carcass (what the AI and the save know) stays where the pawn
/// fell; a body moved since (carried off and dropped) is back at its carcass.
static SPOTS: Mutex<Option<HashMap<usize, (DVec3, DVec3)>>> = Mutex::new(None);

fn note_spot(blocker: usize, hips: DVec3, carcass: DVec3) {
    if let Ok(mut m) = SPOTS.lock() {
        m.get_or_insert_with(HashMap::new).insert(blocker, (hips, carcass));
    }
}

/// pickups.rs: where to aim for the body of this pawn, if a ragdoll laid it somewhere other than its carcass.
pub fn body_spot(blocker: usize, carcass: DVec3) -> Option<DVec3> {
    let m = SPOTS.lock().ok()?;
    let (hips, at) = *m.as_ref()?.get(&blocker)?;
    // (A little give: the carcass may settle a few units after the spot was noted.)
    ((at - carcass).length_squared() < 24.0 * 24.0).then_some(hips)
}

/// A new map: no spots.
pub fn reset_spots() {
    if let Ok(mut m) = SPOTS.lock() {
        *m = None;
    }
}

/// Developer aid: `DXVIEW_GRABTEST="part;hold_secs;dir[;aim]"` tests Posable Bodies without a hand at the mouse. 3 s in,
/// the nearest living pawn on a rebuilt body is killed (a 1000-point shot, the normal path, so it ragdolls); once it
/// lies still the player is put 70 units from it looking at it, takes hold of PARTS[part] (2 head, 3-6 arms, 7-10
/// legs) as a Use on it would ("aim": looks at the part and presses Use, the real pick), turns the view 25 degrees over the hold, then lets go. Screenshots `dir`/grab_held.png
/// (during the hold) and `dir`/grab_rest.png (4 s after letting go); GRAB lines give the part's distance from the
/// hold point.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn grab_test_system(
    mut commands: Commands,
    time: Res<Time>,
    mut player: ResMut<crate::Player>,
    mut flycam: Query<&mut crate::FlyCam>,
    mut hits: ResMut<crate::damage::PawnHits>,
    skels: Query<(Entity, &SkelBody, &crate::ai::Npc, Option<&Ragdoll>)>,
    blockers: Res<crate::actors::Blockers>,
    gts: Query<&GlobalTransform>,
    mut st: Local<(u8, f32, Option<Entity>, f32)>,
    mut skip: Local<Vec<Entity>>,
    mut frob: ResMut<crate::pickups::FrobRequest>,
) {
    let Some(cfg) = env_val!("DXVIEW_GRABTEST").map(str::to_owned) else { return };
    let p: Vec<&str> = cfg.split(';').collect();
    let part: usize = p.first().and_then(|v| v.parse().ok()).unwrap_or(4).clamp(2, PARTS.len() - 1);
    let hold: f32 = p.get(1).and_then(|v| v.parse().ok()).unwrap_or(4.0);
    let dir = p.get(2).copied().unwrap_or(".").to_string();
    let aim = p.get(3) == Some(&"aim");
    let now = time.elapsed_secs();
    let ue = |v: Vec3| {
        let u = dx_level::bevy_to_ue(v.to_array());
        DVec3::new(u[0] as f64, u[1] as f64, u[2] as f64)
    };
    let hips = |s: &SkelBody| s.nodes.first().and_then(|_| {
        let i = s.rig.names.iter().position(|n| n == "DEF-spine")?;
        gts.get(s.nodes[i]).ok().map(|g| ue(g.translation()))
    });
    let look = |flycam: &mut Query<&mut crate::FlyCam>, from: DVec3, at: DVec3, turn: f32| {
        let d = at - from;
        for mut c in flycam.iter_mut() {
            c.yaw = (-d.x).atan2(-d.y) as f32 + turn;
            c.pitch = d.z.atan2(d.truncate().length()) as f32;
        }
    };
    let eye = player.body.location + DVec3::new(0.0, 0.0, player.eye_height);
    match st.0 {
        0 if now > 3.0 => {
            let me = player.body.location;
            let best = skels
                .iter()
                .filter(|(e, s, n, _)| n.state != crate::ai::NpcState::Dead && !s.ragdoll && n.blocker < blockers.list.len() && !skip.contains(e))
                .min_by(|a, b| blockers.list[a.2.blocker].center.distance(me).total_cmp(&blockers.list[b.2.blocker].center.distance(me)));
            if let Some((e, _, n, _)) = best {
                // Near enough for a ragdoll (FAR_UNITS) first.
                let c = blockers.list[n.blocker].center;
                let away = (me - c).truncate().normalize_or(glam::DVec2::X);
                player.body.location = DVec3::new(c.x + away.x * 160.0, c.y + away.y * 160.0, c.z + 10.0);
                player.body.velocity = DVec3::ZERO;
                *st = (6, now, Some(e), 0.0);
            }
        }
        6 if now - st.1 > 1.0 => {
            let Some((e, _, n, _)) = st.2.and_then(|e| skels.get(e).ok()) else { return };
            let c = blockers.list[n.blocker].center;
            let _ = e;
            hits.0.push(crate::damage::PawnHit { world: false, blocker: n.blocker, damage: 1000.0, damage_type: "Shot", hit_loc: c, attacker: None, attacker_pos: player.body.location });
            println!("GRABTEST killed blocker {} at {:?}", n.blocker, c);
            *st = (1, now, Some(e), 0.0);
        }
        1 => {
            let Some((_, s, _, rag)) = st.2.and_then(|e| skels.get(e).ok()) else { return };
            // Didn't go down (invincible): the next one.
            if !s.ragdoll && now - st.1 > 3.0 {
                skip.extend(st.2);
                *st = (0, now, None, 0.0);
                return;
            }
            // Lying still (its physics gone), or 15 s.
            if s.ragdoll && rag.is_none() || now - st.1 > 15.0 {
                let Some(h) = hips(s) else { return };
                let away = (player.body.location - h).truncate().normalize_or(glam::DVec2::X);
                player.body.location = DVec3::new(h.x + away.x * 50.0, h.y + away.y * 50.0, h.z + 30.0);
                player.body.velocity = DVec3::ZERO;
                println!("GRABTEST body at rest at {h:?}, player to {:?}", player.body.location);
                *st = (2, now, st.2, 0.0);
            }
        }
        2 => {
            let Some((_, s, _, _)) = st.2.and_then(|e| skels.get(e).ok()) else { return };
            let Some(h) = hips(s) else { return };
            let Some(segs) = part_segments(s, &gts) else { return };
            let (a, b) = segs[part];
            // "aim": look at the part itself and press Use (the real pick), else at the hips and take it directly.
            if aim {
                look(&mut flycam, eye, ue(a.lerp(b, 0.6)), 0.0);
            } else {
                look(&mut flycam, eye, h, 0.0);
            }
            if now - st.1 > 1.5 && aim {
                frob.0 = true;
                println!("GRABTEST pressed Use aiming at part {part}");
                *st = (7, now, st.2, h.z as f32);
            } else if now - st.1 > 1.5 {
                if let Ok(mut g) = GRAB.lock() {
                    *g = Some(Grab { body: st.2.unwrap(), smooth: None, part, along: 0.7, len: a.distance(b).max(0.02), dist: 0.9, stuck: 0.0, hand: None, target: None });
                }
                if let Ok(mut w) = WAKES.lock() {
                    w.push(skels.get(st.2.unwrap()).map(|x| x.2.blocker).unwrap_or(0));
                }
                println!("GRABTEST took hold of part {part}");
                *st = (3, now, st.2, h.z as f32);
            }
        }
        7 => {
            let took = GRAB.lock().ok().and_then(|g| g.as_ref().map(|g| g.part));
            println!("GRABTEST the Use took hold of {took:?}");
            *st = (3, now, st.2, st.3);
        }
        3 => {
            let k = ((now - st.1) / hold).min(1.0);
            let Some((_, s, _, _)) = st.2.and_then(|e| skels.get(e).ok()) else { return };
            let _ = s;
            // Look a little down and turn 25 degrees over the hold.
            for mut c in flycam.iter_mut() {
                c.pitch += (-0.25 - c.pitch) * 0.1;
                c.yaw += 25f32.to_radians() * time.delta_secs() / hold;
            }
            if (st.3 - 1.0).abs() > 0.5 && k > 0.8 {
                commands.spawn(bevy::render::view::screenshot::Screenshot::primary_window()).observe(bevy::render::view::screenshot::save_to_disk(format!("{dir}/grab_held.png")));
                st.3 = 1.0;
            }
            if k >= 1.0 {
                if let Ok(mut g) = GRAB.lock() {
                    if let Some(gr) = g.as_mut() {
                        release(&mut commands, gr);
                    }
                    *g = None;
                }
                println!("GRABTEST let go");
                *st = (4, now, st.2, 0.0);
            }
        }
        4 if now - st.1 > 4.0 => {
            commands.spawn(bevy::render::view::screenshot::Screenshot::primary_window()).observe(bevy::render::view::screenshot::save_to_disk(format!("{dir}/grab_rest.png")));
            if let Some(h) = st.2.and_then(|e| skels.get(e).ok()).and_then(|x| hips(x.1)) {
                println!("GRABTEST rest hips {h:?}");
            }
            *st = (5, now, st.2, 0.0);
        }
        // Use on it again once it has settled in its new pose (it has to answer where it now lies).
        5 if now - st.1 > 3.0 => {
            let Some((_, s, _, _)) = st.2.and_then(|e| skels.get(e).ok()) else { return };
            let Some(segs) = part_segments(s, &gts) else { return };
            let (a, b) = segs[part];
            look(&mut flycam, eye, ue(a.lerp(b, 0.6)), 0.0);
            if now - st.1 > 4.5 {
                frob.0 = true;
                println!("GRABTEST pressed Use again aiming at part {part}");
                *st = (8, now, st.2, 0.0);
            }
        }
        8 => {
            let took = GRAB.lock().ok().and_then(|g| g.as_ref().map(|g| g.part));
            if took.is_none() && now - st.1 < 2.0 {
                return;
            }
            println!("GRABTEST second Use took hold of {took:?}");
            if took.is_some() {
                if let Some(h) = st.2.and_then(|e| skels.get(e).ok()).and_then(|x| hips(x.1)) {
                    println!("GRABTEST drag start hips {h:?}");
                }
                *st = (10, now, st.2, 0.0);
            } else {
                *st = (9, now, st.2, 0.0);
            }
        }
        // Drag: the player walks backward 90 units a second for 3 s, looking a little down at the hold.
        10 => {
            let back = flycam.iter().next().map(|c| DVec3::new(-(c.yaw as f64).cos(), -(c.yaw as f64).sin(), 0.0)).unwrap_or(DVec3::NEG_X);
            player.body.location += back * 90.0 * time.delta_secs().min(0.1) as f64;
            for mut c in flycam.iter_mut() {
                c.pitch += (-0.35 - c.pitch) * 0.1;
            }
            if now - st.1 > 2.0 && st.3 < 0.5 {
                commands.spawn(bevy::render::view::screenshot::Screenshot::primary_window()).observe(bevy::render::view::screenshot::save_to_disk(format!("{dir}/grab_drag.png")));
                st.3 = 1.0;
            }
            if now - st.1 > 3.0 {
                frob.0 = true;
                println!("GRABTEST drag: Use to let go");
                *st = (11, now, st.2, 0.0);
            }
        }
        11 if now - st.1 > 3.0 => {
            if let Some(h) = st.2.and_then(|e| skels.get(e).ok()).and_then(|x| hips(x.1)) {
                println!("GRABTEST drag end hips {h:?} (held: {})", GRAB.lock().is_ok_and(|g| g.is_some()));
            }
            commands.spawn(bevy::render::view::screenshot::Screenshot::primary_window()).observe(bevy::render::view::screenshot::save_to_disk(format!("{dir}/grab_after.png")));
            *st = (12, now, st.2, 0.0);
        }
        _ => {}
    }
}

#[cfg(test)]
mod grab_tests {
    use super::*;

    /// Posable Bodies' pick: the ray's closest approach to a part's segment.
    #[test]
    fn ray_meets_segment() {
        // A limb lying across the view 1 m ahead, 5 cm below the ray.
        let (t, along, d) = ray_segment(Vec3::ZERO, Vec3::NEG_Z, Vec3::new(-0.2, -0.05, -1.0), Vec3::new(0.2, -0.05, -1.0));
        assert!((t - 1.0).abs() < 1e-4 && (along - 0.5).abs() < 1e-4 && (d - 0.05).abs() < 1e-4, "{t} {along} {d}");
        // Behind the eye: clamped to the start of the ray.
        let (t, _, d) = ray_segment(Vec3::ZERO, Vec3::NEG_Z, Vec3::new(-0.2, 0.0, 1.0), Vec3::new(0.2, 0.0, 1.0));
        assert!(t == 0.0 && (d - 1.0).abs() < 1e-4, "{t} {d}");
    }
}
