//! Enhancement #38, Smarter AI (setting SmarterAI, off by default): people who fight as a group, and a dark that hides.
//!
//! Everything hangs on a few ideas, and no list of classes:
//!
//! - **Drill** (`drill_of`). How good a soldier somebody is, 0 to 1, read from what the original already says about him:
//!   how readily he crouches and sprints sideways in a fight, how well he shoots, how he takes a close fight. A street
//!   thug comes to about 0.2, an NSF terrorist 0.4, a trooper 0.75, a commando 1. A mod's own people get theirs the same
//!   way. The better the drill (and the harder the game), the sharper the eyes and the shorter the surprise.
//! - **Darkness** (`player_vis`). In deep shadow a guard makes you out only up close, closer still when you crouch or keep
//!   still; a light on you gives you away from as far as he can see. Cameras go by the same light.
//! - **On edge** (`put_on_edge`). A search that finds nothing, or an alarm on his own side, leaves a guard on edge for a
//!   while: gun out, quicker to notice.
//! - **Roles** (`role`). Of the people fighting the same enemy the nearer half press, the others hold. When the enemy drops
//!   out of sight the pressers go after him with their guns up while the holders stay and keep his corner under fire.
//! - **Posts** (`post_score`). Between shots a soldier weighs the spots within a second's run: a clear shot, his weapon's
//!   range, low cover, not in the enemy's sights, not on top of a comrade - and moves when one is clearly better.
//! - **Aim takes time** (`aim_time`). Whoever loses his target has to bring the gun back on it: longer for a heavy weapon and
//!   a poor soldier, half as long when the enemy comes out where he went in. Crossing his view fast spoils his aim.
//! - **Grenades flush** (`wants_grenade`). A soldier may carry one. He throws it when the enemy has dug in - gone to ground
//!   where he was last seen, or camping one spot - never as a lucky shot, and one at a time between them all. The arc is
//!   worked out to land there (`lob`), and he picks it for the job: gas to drive someone out near friends, EMP against
//!   running augmentations, a LAM for the best when nobody of theirs is close.
//! - **Word gets round.** A guard who sees you calls the others; one camera look tells the guards near you; alarms carry
//!   further and send people where whoever raised it last saw you; lights going out and doors moving are looked into.

use crate::ai::Npc;
use crate::stealth::{Noise, NoiseKind};
use glam::DVec3;
use std::sync::Mutex;
use unreal_pkg::props::{find, Property, Value};

/// (Not under an overhaul that brings its own way of fighting.)
pub fn on() -> bool {
    setting!("SmarterAI") > 0.5 && !crate::scripts::wits::on()
}

/// Alert indicators over guards' heads (setting AlertIndicators).
pub fn indicators() -> bool {
    setting!("AlertIndicators") > 0.5
}

/// Somebody with at least this much drill fights as a soldier: takes posts, answers alarms, may carry a grenade.
pub const SOLDIER: f32 = 0.3;

/// Per-pawn state for the enhancement (the original's Attacking uses `props`, `repos` and `shot_since_move` too).
#[derive(Debug, Clone, Default)]
pub struct SmartState {
    /// The pawn's own VisibilityThreshold, HearingThreshold, SurprisePeriod and EnemyTimeout.
    pub base: Option<[f32; 4]>,
    /// The pawn's own combat properties (read when it is made).
    pub props: CombatProps,
    /// How good a soldier, 0..1 (worked out on the first frame; robots and animals 0).
    pub drill: f32,
    looked: bool,
    /// Seconds left on edge.
    pub edge: f32,
    /// Seconds left of covering fire on the spot the enemy was last seen.
    pub cover_fire: f32,
    /// Seconds left holding a post while the others press.
    pub hold: f32,
    /// Going after an enemy out of sight with the gun up.
    pub gun_up: bool,
    /// Has seen the player during this fight.
    pub spotted: bool,
    /// Seconds until the gun is back on the target, counted while it is in sight.
    pub aim_left: f32,
    /// Whether the enemy was in sight last frame, and for how long it hasn't been.
    pub was_seen: bool,
    pub unseen: f32,
    lost_at: Option<DVec3>,
    /// Where the enemy has been staying in this fight, and for how long.
    camp: Option<(DVec3, f32)>,
    /// The state last frame (to call out on starting an attack).
    pub was_attacking: bool,
    /// A move picked by `best_firing_position` or `post_score` (or a dash for cover) under way.
    pub repos: Option<Repos>,
    /// Seconds to the next look round for a better post.
    pub post_t: f32,
    /// A shot since the last picked move (each move ends at the Fire label, which shoots before the next pick).
    pub shot_since_move: bool,
    /// Grenades carried, and a throw under way.
    pub grenades: u8,
    pub throw: Option<Throw>,
    /// Reloading last frame (to catch the start of a reload), and holding in cover until it's done.
    pub was_reloading: bool,
    pub in_cover: bool,
}

impl SmartState {
    pub fn new(p: &[Property]) -> SmartState {
        SmartState { props: CombatProps::from_props(p), ..Default::default() }
    }
}

/// The vanilla combat properties ComputeBestFiringPosition reads.
#[derive(Debug, Clone, Default)]
pub struct CombatProps {
    pub avoid_aim: bool,
    pub avoid_accuracy: f32,
    pub close_combat_mult: f32,
    pub sprint: bool,
    pub sprint_rate: f32,
    pub min_range: f64,
    pub max_range: f64,
}

impl CombatProps {
    pub fn from_props(p: &[Property]) -> CombatProps {
        let f = |n: &str, d: f32| match find(p, n) {
            Some(Value::Float(v)) => *v,
            Some(Value::Int(v)) => *v as f32,
            _ => d,
        };
        let b = |n: &str| matches!(find(p, n), Some(Value::Bool(true)));
        CombatProps {
            avoid_aim: b("bAvoidAim"),
            avoid_accuracy: f("AvoidAccuracy", 0.4),
            close_combat_mult: f("CloseCombatMult", 0.0),
            sprint: b("bSprint"),
            sprint_rate: f("SprintRate", 0.0),
            min_range: f("MinRange", 0.0) as f64,
            max_range: f("MaxRange", 4000.0) as f64,
        }
    }
}

/// A combat move under way: where to, for how long so far, and whether the pawn faces (and fires at) the enemy on
/// the way (StrafeFacing) or the way it goes (MoveTo).
#[derive(Debug, Clone, Copy)]
pub struct Repos {
    pub dest: DVec3,
    pub t: f32,
    pub max_t: f32,
    pub strafe: bool,
    /// Running for cover to reload.
    pub cover: bool,
}

/// A grenade throw under way: turning toward `aim`, then the swing; it leaves the hand half way through.
#[derive(Debug, Clone)]
pub struct Throw {
    pub class: &'static str,
    pub aim: DVec3,
    pub t: f32,
    pub swing: Option<f32>,
    pub thrown: bool,
}

/// How good a soldier somebody is, 0..1, from the original's own numbers for him: a quarter each for crouching
/// (CrouchRate) and sprinting sideways (SprintRate) in a fight, for aim (BaseAccuracy, 0 best, 1.2 the worst) and for
/// nerve close up (CloseCombatMult, 0.3 most people, 0.5 the elite).
pub fn drill_of(crouch: f32, sprint: f32, accuracy: f32, close: f32) -> f32 {
    let part = |v: f32| v.clamp(0.0, 1.0) * 0.25;
    part(crouch) + part(sprint) + part(1.2 - accuracy) + part((close - 0.3) / 0.2)
}

/// How hard the game is, 0 (Easy) to 1 (Realistic).
fn hardness() -> f32 {
    ((crate::travel::combat_difficulty() - 1.0) / 3.0).clamp(0.0, 1.0)
}

/// Each frame, on or off: the senses from the pawn's own numbers, sharpened by drill, difficulty and being on edge.
pub fn tune(npc: &mut Npc, dt: f32) {
    if !npc.smart.looked {
        npc.smart.looked = true;
        if !npc.animal && !npc.hp_body.robot {
            let p = &npc.smart.props;
            npc.smart.drill = drill_of(npc.crouch_rate, p.sprint_rate, npc.base_accuracy, p.close_combat_mult);
            // The boss fighters have weapons enough of their own.
            let ordinary = npc.hp_body.defaults.iter().copied().fold(0.0, f32::max) < 300.0;
            if soldier(npc) && ordinary && (crate::sound::frand() < npc.smart.drill * 0.6 || env_on!("DXVIEW_NADETEST")) {
                npc.smart.grenades = 1;
            }
        }
    }
    let base = *npc.smart.base.get_or_insert([npc.vis_threshold, npc.hear_threshold, npc.surprise, npc.enemy_timeout]);
    let [mut vis, mut hear, mut surprise, mut timeout] = base;
    npc.smart.edge = (npc.smart.edge - dt).max(0.0);
    if on() {
        // (An overhaul fits its people to the difficulty itself.)
        if !crate::overhaul::active() {
            let (d, h) = (npc.smart.drill, hardness());
            vis *= 1.0 - (0.15 + 0.35 * h) * d;
            hear *= 1.0 - 0.2 * h * d;
            surprise *= 1.0 - (0.2 + 0.4 * h) * d;
            timeout *= 1.0 + d;
        }
        if npc.smart.edge > 0.0 {
            hear *= 0.75;
            surprise *= 0.6;
            npc.weapon_drawn = npc.weapon_drawn || npc.weapon.is_some();
        }
    }
    npc.vis_threshold = vis;
    npc.hear_threshold = hear;
    npc.surprise = surprise;
    npc.enemy_timeout = timeout;
}

/// Fights as a soldier.
pub fn soldier(npc: &Npc) -> bool {
    npc.smart.drill >= SOLDIER
}

/// Smarter AI: a soldier answers an alarm of his own side (or of nobody's), whoever set it off.
pub fn answers_alarm(npc: &Npc, alarm_side: &str) -> bool {
    on() && soldier(npc) && npc.weapon.is_some() && (alarm_side.is_empty() || alarm_side.eq_ignore_ascii_case(&npc.alliance))
}

/// On edge for so many seconds.
pub fn put_on_edge(npc: &mut Npc, secs: f32) {
    npc.smart.edge = npc.smart.edge.max(secs);
}

/// A search ended without finding anyone.
pub fn search_failed(npc: &mut Npc) {
    put_on_edge(npc, 60.0);
}

/// What ComputeBestFiringPosition needs to know about the fight.
pub struct FirePosIn {
    pub me: DVec3,
    pub radius: f64,
    pub ground_speed: f64,
    pub enemy: DVec3,
    pub enemy_radius: f64,
    /// The enemy's facing (radians).
    pub enemy_yaw: f64,
    pub enemy_is_player: bool,
    /// The enemy holds a weapon (Enemy.Weapon != None) and its ranges (GetPawnWeaponRanges: min, max).
    pub enemy_armed: bool,
    pub enemy_min: f64,
    pub enemy_max: f64,
    /// Our weapon's minimum and most accurate range.
    pub self_min: f64,
    pub self_max: f64,
    pub can_strafe: bool,
    pub reloading: bool,
}

pub enum FirePos {
    /// DEST_SameLocation: stay and shoot.
    Same,
    /// DEST_NewLocation.
    New(DVec3),
    /// DEST_Failure: nowhere better (PickDestination then paths toward the enemy, or stays).
    Fail,
}

fn yaw_dir(yaw: f64) -> DVec3 {
    DVec3::new(yaw.cos(), yaw.sin(), 0.0)
}

/// ScriptedPawn.ComputeBestFiringPosition, the original's own rule. `try_loc(pos, min)`
/// is TryLocation (AIDirectionReachable that way, bDefendHome), returning where the pawn can actually get to;
/// `random_dest(yaw, max)` is the AIPickRandomDestination fallback (biased toward `yaw`).
/// uc: ScriptedPawn.ComputeBestFiringPosition
pub fn best_firing_position(
    p: &CombatProps,
    i: &FirePosIn,
    rand: &mut dyn FnMut() -> f32,
    try_loc: &mut dyn FnMut(DVec3, f64) -> Option<DVec3>,
    random_dest: &mut dyn FnMut(f64, f64) -> Option<DVec3>,
) -> FirePos {
    use std::f64::consts::PI;
    let extra = i.enemy_radius * 0.5;
    let fudge = 100.0;
    let min_area = 35.0;
    let mut self_min = i.self_min;
    let mut self_max = i.self_max.min(1200.0);
    let enemy_min = i.enemy_min;
    let enemy_max = i.enemy_max.min(1200.0);
    // Hack, to prevent non-strafing NPCs from trying to back up.
    if !i.can_strafe {
        self_min = 0.0;
    }
    let min_dist = i.enemy_radius + i.radius - (extra + 1.0);
    self_min = self_min.max(min_dist).max(p.min_range);
    self_max = self_max.min(p.max_range);
    let to_me = i.me - i.enemy;
    let dist = to_me.length();
    let mut inner = [self_min, self_max];
    let mut outer = [self_min, self_max];
    if self_max > enemy_min {
        inner[1] = enemy_min;
    }
    if self_min < enemy_max && i.can_strafe {
        outer[0] = enemy_max;
    }
    if outer[1] - outer[0] < min_area {
        outer = [0.0, 0.0];
    }
    if inner[1] - inner[0] < min_area {
        inner = outer;
        outer = [0.0, 0.0];
    }
    // If the enemy can reach us through our entire weapon range, just use the range.
    if inner[0] >= inner[1] && outer[0] >= outer[1] {
        inner = [self_min, self_max];
    }
    for r in inner.iter_mut().chain(outer.iter_mut()) {
        *r += extra;
    }
    let inner_ok = inner[0] < inner[1];
    let outer_ok = outer[0] < outer[1];
    if !inner_ok {
        return FirePos::Fail;
    }
    let rel_yaw = to_me.y.atan2(to_me.x);
    // The angle between where the enemy faces and where we stand from it.
    let mut h = rel_yaw - i.enemy_yaw;
    h = h.sin().atan2(h.cos());
    let mut away = dist;
    let mut across = 0.0f64;
    let max_dist = i.ground_speed * 0.6;
    let margin = ((inner[1] - inner[0]) * 0.5).min(fudge);
    if away < inner[0] {
        away = inner[0] + margin;
    } else if away > inner[1] {
        away = inner[1] - margin;
    }
    if outer_ok {
        let margin = ((outer[1] - outer[0]) * 0.5).min(fudge);
        if away > outer[1] {
            away = outer[1] - margin;
        }
    }
    away = away.clamp(dist - max_dist, dist + max_dist);
    // Used to determine whether NPCs should sprint / avoid aim.
    let mut move_mult = 1.0f32;
    if dist <= 180.0 && i.enemy_is_player && i.enemy_armed && enemy_max < 180.0 {
        move_mult = p.close_combat_mult;
    }
    if p.avoid_aim && rand() <= p.avoid_accuracy * move_mult && away < enemy_max + max_dist + 50.0 && away < 800.0 && i.enemy_armed {
        // Inside the enemy's aim (within two of our radii either side of where it faces): step across it.
        let angle = if dist > 0.0 { (i.radius * 2.0 / dist).atan() } else { PI * 0.5 };
        if h.abs() <= angle {
            let pad = 128.0 / 32768.0 * PI;
            across = if h < 0.0 { (-angle - h) - pad } else { (angle - h) + pad };
            if rand() < 0.05 {
                across = -across;
            }
        }
    }
    let reload_mult = if i.reloading && i.enemy_is_player { 0.5 } else { 1.0 };
    let mut sprint = None;
    if p.sprint && i.can_strafe && rand() <= p.sprint_rate * 0.5 * move_mult * reload_mult && (outer_ok || inner[1] > 100.0) {
        // Sprint on long-range weapons only: off to one side of the enemy.
        let to_enemy = (-to_me).y.atan2(-to_me.x);
        let side = if rand() < 0.5 { PI * 0.5 } else { -PI * 0.5 };
        // A quarter turn either way from the enemy, then RandomBiasedRotation at focus 0.5 round that (flat).
        let yaw = to_enemy + side + imsim_core::rotation::biased_offset(0.5, rand() as f64);
        sprint = Some(yaw_dir(yaw) * i.ground_speed * (rand() as f64 + 0.5));
    }
    if across == 0.0 && away == dist && sprint.is_none() {
        return FirePos::Same;
    }
    let min = i.radius + 16.0;
    let mut dest = None;
    if rand() >= 1.0 / 40.0 {
        if across != 0.0 && away != dist {
            dest = try_loc(i.enemy + yaw_dir(rel_yaw + across) * away, min);
        }
        if dest.is_none() && away != dist {
            dest = try_loc(i.enemy + yaw_dir(rel_yaw) * away, min);
        }
        if dest.is_none() && across != 0.0 {
            dest = try_loc(i.enemy + yaw_dir(rel_yaw + across) * dist, min);
        }
        if dest.is_none() {
            if let Some(v) = sprint {
                dest = try_loc(i.me + v, min);
            }
        }
    }
    if dest.is_none() {
        if move_mult >= 0.5 || rand() <= move_mult {
            dest = random_dest(rel_yaw + PI, max_dist);
        } else {
            return FirePos::Same;
        }
    }
    match dest {
        Some(d) => FirePos::New(d),
        None => FirePos::Fail,
    }
}

// ---- Posts and roles ----

/// What a pawn does in a fight shared with others.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Role {
    /// Goes at the enemy.
    Press,
    /// Keeps its distance and covers.
    Hold,
}

/// Of `all` people fighting the same enemy, `nearer` of them closer to it than this one: the nearer half (rounded up)
/// press. Someone alone presses.
pub fn role(nearer: usize, all: usize) -> Role {
    if nearer < all.div_ceil(2) {
        Role::Press
    } else {
        Role::Hold
    }
}

/// What makes one spot better than another.
#[derive(Debug, Clone, Copy, Default)]
pub struct Spot {
    /// To the enemy, and how far to run there.
    pub dist: f64,
    pub run: f64,
    /// The enemy (armed) faces that way: the angle off its aim, in radians.
    pub off_aim: f64,
    /// Something hides the lower body from the enemy, the gun still clears it.
    pub low_cover: bool,
    /// To the nearest comrade.
    pub friend: f64,
}

/// How good a spot is for fighting from, for a weapon best used at `ideal`. (Only spots with a clear shot are asked about.)
pub fn post_score(s: &Spot, ideal: f64) -> f64 {
    let mut v = -((s.dist - ideal).abs() / ideal.max(1.0)).min(1.5);
    // In the enemy's sights: worst dead ahead, nothing from 20 degrees off.
    v -= 0.6 * (1.0 - s.off_aim / 20f64.to_radians()).max(0.0);
    if s.low_cover {
        v += 0.5;
    }
    if s.friend < 160.0 {
        v -= 0.5 * (1.0 - s.friend / 160.0);
    }
    v - 0.15 * s.run / 240.0
}

/// Seconds between looks round for a better post.
pub fn post_wait(npc: &Npc) -> f32 {
    2.4 - 1.4 * npc.smart.drill
}

// ---- Losing and finding the target ----

/// How long it takes to bring a gun of this Mass back on a target.
pub fn aim_time(drill: f32, mass: f32, where_expected: bool) -> f32 {
    let t = 0.6 - 0.35 * drill + (mass / 200.0).min(0.25);
    if where_expected {
        t * 0.5
    } else {
        t
    }
}

/// Each frame of a fight. `seen` = the enemy is in sight now, at `at`; `role` = this pawn's part in it. Returns whether the
/// gun is on the target.
pub fn combat_tick(npc: &mut Npc, seen: bool, at: DVec3, target_is_player: bool, others: bool, role: Role, dt: f32) -> bool {
    // Sight of the enemy flickers (a doorway, cover, the 0.1 s sight checks): only losing it for half a second counts.
    const LOST: f32 = 0.5;
    if !on() {
        npc.smart.cover_fire = 0.0;
        npc.smart.hold = 0.0;
        npc.smart.gun_up = false;
        return true;
    }
    if seen {
        if target_is_player {
            npc.smart.spotted = true;
        }
        // Out where it went in: the gun was waiting there.
        if npc.smart.lost_at.take().is_some_and(|l| l.distance(at) < 200.0) {
            npc.smart.aim_left *= 0.5;
        }
        npc.smart.camp = match npc.smart.camp {
            Some((c, t)) if c.distance(at) < 120.0 => Some((c, t + dt)),
            _ => Some((at, 0.0)),
        };
        npc.smart.cover_fire = 0.0;
        npc.smart.hold = 0.0;
        npc.smart.gun_up = false;
        npc.smart.unseen = 0.0;
        npc.smart.aim_left -= dt;
        npc.smart.was_seen = true;
    } else {
        npc.smart.unseen += dt;
        if npc.smart.was_seen && npc.smart.unseen >= LOST {
            npc.smart.was_seen = false;
            npc.smart.lost_at = Some(npc.last_pos);
            npc.smart.aim_left = aim_time(npc.smart.drill, npc.weapon.as_ref().map_or(10.0, |w| w.mass), false);
            if soldier(npc) && npc.smart.spotted {
                if role == Role::Hold && others {
                    // Covers the ones going in.
                    npc.smart.hold = 4.0;
                    npc.smart.cover_fire = 1.0 + 1.5 * npc.smart.drill;
                } else {
                    npc.smart.gun_up = npc.can_strafe && npc.smart.drill >= 0.5;
                }
            }
        }
        npc.smart.hold = (npc.smart.hold - dt).max(0.0);
        npc.smart.cover_fire = (npc.smart.cover_fire - dt).max(0.0);
        if npc.smart.unseen > 3.0 {
            npc.smart.gun_up = false;
        }
    }
    npc.smart.aim_left <= 0.0
}

/// A fresh attack.
pub fn attack_started(npc: &mut Npc) {
    let s = &mut npc.smart;
    s.aim_left = aim_time(s.drill, npc.weapon.as_ref().map_or(10.0, |w| w.mass), false);
    s.spotted = false;
    s.lost_at = None;
    s.camp = None;
    s.cover_fire = 0.0;
    s.hold = 0.0;
    s.gun_up = false;
    s.repos = None;
    s.throw = None;
    s.post_t = 0.0;
}

/// Extra inaccuracy against a target that crosses the shooter's view: by how fast it sweeps by (radians a second), less
/// for the well drilled. `to` = from the shooter to the target.
pub fn crossing_error(vel: DVec3, to: DVec3, drill: f32) -> f64 {
    if !on() {
        return 0.0;
    }
    let dir = to.normalize_or_zero();
    let across = (vel - dir * vel.dot(dir)).length();
    (across / to.length().max(64.0) * 0.3 * (1.2 - drill as f64)).min(0.3)
}

// ---- Grenades ----

/// Between two throws, whoever makes them.
const THROW_GAP: f32 = 15.0;
static LAST_THROW: Mutex<Option<f32>> = Mutex::new(None);

/// The enemy has dug in: out of sight for two seconds since this pawn last saw it, or camping one spot for six.
pub fn wants_grenade(npc: &Npc, now: f32) -> bool {
    let s = &npc.smart;
    if !on() || s.grenades == 0 || !s.spotted || s.throw.is_some() {
        return false;
    }
    let gone = !s.was_seen && (2.0..6.0).contains(&s.unseen);
    let camping = s.was_seen && s.camp.is_some_and(|(_, t)| t > 6.0);
    (gone || camping) && LAST_THROW.lock().is_ok_and(|l| l.is_none_or(|t| now - t > THROW_GAP || now < t))
}

/// A throw begins: nobody else's for a while.
pub fn throw_begins(npc: &mut Npc, now: f32) {
    npc.smart.camp = None;
    if let Ok(mut l) = LAST_THROW.lock() {
        *l = Some(now);
    }
}

/// The right one for the job. `friend` = how far the nearest comrade is from where it will land.
pub fn grenade_for(drill: f32, friend: f64, enemy_augs_on: bool) -> &'static str {
    if enemy_augs_on {
        "EMPGrenade"
    } else if drill >= 0.7 && friend > 640.0 {
        "LAM"
    } else {
        "GasGrenade"
    }
}

/// The velocity that takes a grenade from `from` to `to` in `t` seconds under gravity `g`.
pub fn lob(from: DVec3, to: DVec3, t: f64, g: f64) -> DVec3 {
    (to - from) / t + DVec3::Z * (0.5 * g * t)
}

// ---- Eyes ----

/// How much faster a guard's suspicion grows: up to twice within 600 units, and half again on edge.
pub fn rise_mult(npc: &Npc, dist: f64) -> f32 {
    if !on() {
        return 1.0;
    }
    let near = 1.0 + (1.0 - dist / 600.0).clamp(0.0, 1.0) as f32;
    near * if npc.smart.edge > 0.0 { 1.5 } else { 1.0 }
}

/// The player's visibility to a pawn `dist` away: in deep shadow it only makes you out within a short range (shorter
/// still crouched or keeping still).
pub fn player_vis(vis: f32, light: f32, dist: f64, crouched: bool, speed: f64) -> f32 {
    if !on() {
        return vis;
    }
    let mut v = vis;
    // Light on you below about 0.12 is shadow; the deeper the shadow, the closer they have to be.
    let shadow = (1.0 - light / 0.12).clamp(0.0, 1.0);
    if shadow > 0.0 {
        let moving = (speed / 320.0).clamp(0.0, 1.0);
        let mut reach = 160.0 + 440.0 * (1.0 - shadow as f64) + 200.0 * moving;
        if crouched {
            reach *= 0.6;
        }
        if dist > reach {
            // Beyond it they see a shape at most: fading out over a further half of the reach.
            let k = (1.0 - (dist - reach) / (reach * 0.5)).clamp(0.0, 1.0) as f32;
            v *= k;
        }
    }
    v
}

/// How far a camera makes you out: 0.6 of its range in the dark to 1.4 in bright light (at `light` on you).
pub fn camera_range(range: f64, light: f32) -> f64 {
    if on() {
        range * (0.6 + 0.8 * (light as f64 / 0.4).clamp(0.0, 1.0))
    } else {
        range
    }
}

/// The longest it can be.
pub fn camera_reach(range: f64) -> f64 {
    if on() {
        range * 1.4
    } else {
        range
    }
}

/// How long a camera has to look before it raises the alarm: down to about half close under it.
pub fn camera_delay(delay: f32, dist: f64, range: f64) -> f32 {
    if on() {
        delay * (0.45 + 0.55 * (dist / range.max(1.0)).clamp(0.0, 1.0) as f32)
    } else {
        delay
    }
}

static NOISES: Mutex<Vec<Noise>> = Mutex::new(Vec::new());

/// A noise made outside the systems that hold the Noises resource (heard by the NPCs next frame).
// native: Actor.MakeNoise
// native: Actor.AISendEvent
pub fn push_noise(n: Noise) {
    if let Ok(mut q) = NOISES.lock() {
        q.push(n);
    }
}

/// A camera has had the player in view for a second: the guards near him are told, once a look.
pub fn camera_tells(player_pos: DVec3) {
    if on() || rule!("bHardcoreAI1") {
        push_noise(Noise {
            pos: player_pos,
            volume: 1.0,
            radius: 900.0,
            maker: None,
            instigator: Some(crate::ai::Target::Player),
            kind: NoiseKind::Alert,
        });
    }
}

/// A guard that sees the player calls out (an Alert others nearby come to look at).
pub fn call_out(at: DVec3, who: usize) -> Option<Noise> {
    on().then_some(Noise {
        pos: at,
        volume: 1.0,
        radius: 1200.0,
        maker: Some(crate::ai::Target::Pawn(who)),
        instigator: Some(crate::ai::Target::Player),
        kind: NoiseKind::Alert,
    })
}

pub fn take_noises() -> Vec<Noise> {
    NOISES.lock().map(|mut q| std::mem::take(&mut *q)).unwrap_or_default()
}

/// What a guard can notice happening in the world.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Disturb {
    /// A light went out.
    LightOut,
    /// A door opened (or closed) by the player.
    Door,
}

static DISTURB: Mutex<Vec<(DVec3, Disturb)>> = Mutex::new(Vec::new());

pub fn disturb(at: DVec3, kind: Disturb) {
    if !on() {
        return;
    }
    if let Ok(mut q) = DISTURB.lock() {
        if q.len() < 32 {
            q.push((at, kind));
        }
    }
}

pub fn take_disturbances() -> Vec<(DVec3, Disturb)> {
    DISTURB.lock().map(|mut q| std::mem::take(&mut *q)).unwrap_or_default()
}

/// How far a guard notices a disturbance it can see.
pub fn disturb_range(kind: Disturb) -> f64 {
    match kind {
        Disturb::LightOut => 1800.0,
        Disturb::Door => 1200.0,
    }
}

pub fn reset_level() {
    if let Ok(mut l) = LAST_THROW.lock() {
        *l = None;
    }
    if let Ok(mut q) = NOISES.lock() {
        q.clear();
    }
    if let Ok(mut q) = DISTURB.lock() {
        q.clear();
    }
}

#[cfg(test)]
mod tests {
    use glam::DVec3;

    #[test]
    fn darkness_limits_sight_range() {
        crate::settings::set("SmarterAI", 1.0);
        // Pitch dark, standing still: seen up close, not from across the room.
        assert!(super::player_vis(0.5, 0.0, 120.0, false, 0.0) > 0.0);
        assert_eq!(super::player_vis(0.5, 0.0, 800.0, false, 0.0), 0.0);
        // Lit: the whole sight radius.
        assert!(super::player_vis(0.5, 0.5, 2000.0, false, 0.0) > 0.0);
        crate::settings::set("SmarterAI", 0.0);
        assert_eq!(super::player_vis(0.5, 0.0, 800.0, false, 0.0), 0.5);
    }

    fn input(me: DVec3, enemy_max: f64) -> super::FirePosIn {
        super::FirePosIn {
            me,
            radius: 20.0,
            ground_speed: 200.0,
            enemy: DVec3::ZERO,
            enemy_radius: 20.0,
            enemy_yaw: 0.0,
            enemy_is_player: true,
            enemy_armed: true,
            enemy_min: 0.0,
            enemy_max,
            self_min: 0.0,
            self_max: 1000.0,
            can_strafe: true,
            reloading: false,
        }
    }

    #[test]
    fn steps_out_of_the_enemys_aim() {
        // Standing right where an armed enemy faces: step across his aim, keeping the range.
        let p = super::CombatProps { avoid_aim: true, avoid_accuracy: 1.0, close_combat_mult: 0.3, max_range: 1000.0, ..Default::default() };
        let mut rand = || 0.5f32;
        let mut try_loc = |pos: DVec3, _min: f64| Some(pos);
        let mut random_dest = |_y: f64, _m: f64| None;
        match super::best_firing_position(&p, &input(DVec3::new(400.0, 0.0, 0.0), 1200.0), &mut rand, &mut try_loc, &mut random_dest) {
            super::FirePos::New(d) => {
                assert!((d.length() - 400.0).abs() < 1.0, "{d:?}");
                assert!(d.y > 10.0, "{d:?}");
            }
            _ => panic!("expected a new spot"),
        }
    }

    #[test]
    fn backs_off_from_a_knife() {
        // The enemy holds a melee weapon: back out beyond its reach (at most 0.6 s of running per move).
        let p = super::CombatProps { max_range: 1000.0, ..Default::default() };
        let mut rand = || 0.5f32;
        let mut try_loc = |pos: DVec3, _min: f64| Some(pos);
        let mut random_dest = |_y: f64, _m: f64| None;
        match super::best_firing_position(&p, &input(DVec3::new(60.0, 0.0, 0.0), 96.0), &mut rand, &mut try_loc, &mut random_dest) {
            super::FirePos::New(d) => assert!((d.length() - 180.0).abs() < 1.0, "{d:?}"),
            _ => panic!("expected a new spot"),
        }
        // Well inside our range against a gun and out of his aim: stay and shoot.
        let mut rand = || 0.9f32;
        let mut input = input(DVec3::new(0.0, 400.0, 0.0), 1200.0);
        input.enemy_yaw = 0.0;
        assert!(matches!(
            super::best_firing_position(&p, &input, &mut rand, &mut try_loc, &mut random_dest),
            super::FirePos::Same
        ));
    }

    #[test]
    fn drill_from_the_originals_numbers() {
        // CrouchRate, SprintRate, BaseAccuracy, CloseCombatMult as the game's classes have them.
        let thug = super::drill_of(0.2, 0.5, 1.2, 0.3);
        let rebel = super::drill_of(0.25, 0.25, 0.2, 0.3);
        let trooper = super::drill_of(1.0, 1.0, 0.2, 0.3);
        let commando = super::drill_of(1.0, 1.0, 0.2, 0.5);
        assert!(thug < super::SOLDIER && super::SOLDIER < rebel && rebel < trooper && trooper < commando, "{thug} {rebel} {trooper} {commando}");
        assert!(super::aim_time(commando, 10.0, false) < super::aim_time(thug, 10.0, false));
    }

    #[test]
    fn half_press_half_hold() {
        use super::Role::*;
        assert_eq!(super::role(0, 1), Press);
        assert_eq!([super::role(0, 3), super::role(1, 3), super::role(2, 3)], [Press, Press, Hold]);
    }

    #[test]
    fn better_posts() {
        let s = super::Spot { dist: 600.0, run: 0.0, off_aim: 1.0, low_cover: false, friend: 1000.0 };
        let v = super::post_score(&s, 600.0);
        assert!(super::post_score(&super::Spot { low_cover: true, run: 200.0, ..s }, 600.0) > v);
        for worse in [super::Spot { off_aim: 0.0, ..s }, super::Spot { friend: 40.0, ..s }, super::Spot { dist: 200.0, ..s }] {
            assert!(super::post_score(&worse, 600.0) < v);
        }
    }

    #[test]
    fn a_lob_lands_where_it_was_meant() {
        let (from, to, g) = (DVec3::new(10.0, 20.0, 50.0), DVec3::new(900.0, -300.0, -40.0), 950.0);
        let v = super::lob(from, to, 1.2, g);
        let at = from + v * 1.2 - DVec3::Z * (0.5 * g * 1.2 * 1.2);
        assert!(at.distance(to) < 1e-6);
    }
}
