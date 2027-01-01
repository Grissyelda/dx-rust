//! Getting round what stands in the way: bodies, the player, carried crates; and what is stepped on.

use super::*;

/// A pawn walking round an obstacle: which way it's turning (-1 left, 1 right, 0 not), the way it would try next,
/// what it's going round (a blocker by its place in the list; `AVOID_PLAYER` for the player), and its timers.
#[derive(Clone, Copy, Debug, Default)]
pub struct Avoid {
    pub(super) turn: i8,
    pub(super) next: i8,
    pub(super) actor: Option<usize>,
    pub(super) bump_t: f32,
    pub(super) give_up_t: f32,
    pub(super) cleared: bool,
}

/// The player landed on something (the world's index for it, his falling speed, his velocity then): sorted out by
/// `stomp_step` if it was a pawn.
pub(super) static STOMPS: std::sync::Mutex<Vec<(usize, f64, DVec3)>> = std::sync::Mutex::new(Vec::new());

/// The hop a pawn gave the player for landing on it.
pub(super) static STOMP_KICK: std::sync::Mutex<Option<DVec3>> = std::sync::Mutex::new(None);

pub fn stomp(on: usize, vz: f64, vel: DVec3) {
    if let Ok(mut s) = STOMPS.lock() {
        // Landings on things that aren't pawns (or on pawns not updated) are never taken: keep only the latest few.
        if s.len() >= 8 {
            s.remove(0);
        }
        s.push((on, vz, vel));
    }
}

pub fn take_stomp_kick() -> Option<DVec3> {
    STOMP_KICK.lock().ok()?.take()
}

/// Something landing on a pawn (the player, here). A swimming pawn is shoved by half the lander's velocity scaled by
/// the masses (lander / pawn, each at least 1). Otherwise, when the drop times the lander's mass is past 7500, the
/// pawn takes 1 - (lander / pawn mass) x (fall speed / 100) of 'stomped' damage at the top of its head - but people
/// don't take it from a player they aren't hostile to. Either way the lander is thrown off: its velocity plus 25..50
/// in a random flat direction, and 50 up.
/// uc: ScriptedPawn.SupportActor, ScriptedPawn.WillTakeStompDamage, HumanCivilian.WillTakeStompDamage, HumanMilitary.WillTakeStompDamage, HumanThug.WillTakeStompDamage
pub(super) fn stomp_step(npc: &mut Npc, lvl: &dx_level::Level, center: DVec3, player_mass: f64, hits: &mut Vec<crate::damage::PawnHit>) {
    let mine: Vec<(f64, DVec3)> = match STOMPS.lock() {
        Ok(mut s) => {
            let (m, rest): (Vec<_>, Vec<_>) = s.drain(..).partition(|x| x.0 == npc.blocker);
            *s = rest;
            m.into_iter().map(|(_, vz, v)| (vz, v)).collect()
        }
        Err(_) => return,
    };
    let lander = player_mass.max(1.0);
    let me = npc.params.mass.max(1.0);
    for (vz, vel) in mine {
        let swimming = npc.body.as_ref().is_some_and(|b| b.physics == imsim_core::movement::Physics::Swimming);
        if swimming {
            if let Some(b) = npc.body.as_mut() {
                b.velocity += vel * 0.5 * lander / me;
            }
        } else {
            let damage = 1.0 - (lander / me) * (vz / 100.0);
            let human = ["HumanCivilian", "HumanMilitary", "HumanThug"]
                .iter()
                .any(|c| crate::classtree::is_a(&lvl.actors[npc.actor].class, c));
            let is = |c: &str| crate::classtree::is_a(&lvl.actors[npc.actor].class, c);
            // (An overhaul spares pets and cleaner bots unless told otherwise.)
            let spared = crate::overhaul::active()
                && ((!their!("bStompDomesticAnimals") && (is("Cat") || is("Dog"))) || (!their!("bStompVacbots") && is("CleanerBot")));
            let takes = (!human || npc.hates("Player")) && !spared;
            if vz * lander < -7500.0 && damage > 0.0 && takes {
                hits.push(crate::damage::PawnHit {
                    blocker: npc.blocker,
                    damage: damage as f32,
                    damage_type: "stomped",
                    hit_loc: center + DVec3::new(0.0, 0.0, npc.params.height - 1.0),
                    attacker: None,
                    attacker_pos: center + DVec3::new(0.0, 0.0, npc.params.height),
                    world: false,
                });
            }
        }
        let a = crate::sound::frand() as f64 * std::f64::consts::TAU;
        let push = DVec3::new(a.cos(), a.sin(), 0.0) * (crate::sound::frand() as f64 * 25.0 + 25.0);
        let mut v = push + vel;
        v.z = 50.0;
        if let Ok(mut k) = STOMP_KICK.lock() {
            *k = Some(v);
        }
    }
}

/// The player, as what a pawn is going round.
pub(super) const AVOID_PLAYER: usize = usize::MAX - 1;

/// The obstacle's cylinder: a blocker by its place in the list, or the player.
pub(super) fn avoid_cylinder<'a>(blockers: &'a [Cylinder], player: Option<&'a Cylinder>, key: usize) -> Option<&'a Cylinder> {
    if key == AVOID_PLAYER {
        player
    } else {
        blockers.get(key).filter(|c| c.radius > 0.0)
    }
}

/// Each pawn's current turn and obstacle by its blocker, so two pawns going round each other agree on sides.
pub(super) static TURNS: std::sync::Mutex<Vec<(usize, i8, Option<usize>)>> = std::sync::Mutex::new(Vec::new());

pub(super) fn turn_of(actor: usize) -> Option<(i8, Option<usize>)> {
    TURNS.lock().ok()?.iter().find(|t| t.0 == actor).map(|t| (t.1, t.2))
}

pub(super) fn note_turn(actor: usize, a: &Avoid) {
    if let Ok(mut t) = TURNS.lock() {
        t.retain(|x| x.0 != actor);
        if a.turn != 0 {
            t.push((actor, a.turn, a.actor));
        }
    }
}

/// Yaw of a flat direction in Unreal units (0..65536).
pub(super) fn yaw_units(v: DVec3) -> i32 {
    ((v.y.atan2(v.x) / std::f64::consts::TAU * 65536.0).round() as i32).rem_euclid(65536)
}

/// A pawn walking into a person or a decoration (not a wall or a door) starts going round it: on the side away
/// from where the obstacle lies relative to its way. While it does, its goal becomes a point 400 out a quarter
/// turn off the obstacle's direction, until the way to its real goal no longer runs into it; if its goal is inside
/// the obstacle and nearer than the obstacle's middle, it aims for the obstacle's near edge instead. It stops
/// once it is well clear (more than twice its own size away) or the obstacle is gone, and gives up 1.5 s after the
/// last time it was steering. A fresh bump re-aims at most every 0.2 s; two pawns going round each other take the
/// same side. Not ported: the stuck-destination fallback (kicking a blocking decoration apart or backing off after
/// several failed attempts), which only states that check their destination use.
/// uc: ScriptedPawn.Bump, ScriptedPawn.AlterDestination, ScriptedPawn.HandleTurn (deviation: no stuck fallback)
#[allow(clippy::too_many_arguments)]
pub(super) fn steer_round(npc: &mut Npc, blockers: &[Cylinder], player: Option<&Cylinder>, loc: DVec3, radius: f64, height: f64, wish: DVec3, dt: f32) -> DVec3 {
    let a = &mut npc.avoid;
    a.bump_t -= dt;
    a.give_up_t -= dt;
    let speed = DVec3::new(wish.x, wish.y, 0.0).length();
    if speed < 1e-6 {
        return wish;
    }
    let dest = loc + DVec3::new(wish.x, wish.y, 0.0) / speed * 160.0;
    let obstacle = a.actor.and_then(|k| avoid_cylinder(blockers, player, k));
    let old = a.turn;
    if a.turn != 0 {
        let gone = match obstacle {
            None => true,
            Some(o) => a.cleared || !in_cylinder(o, loc, radius * 2.0, height * 2.0),
        };
        if gone {
            a.turn = 0;
        }
    }
    let mut goal = dest;
    if let (true, Some(o)) = (a.turn != 0, obstacle) {
        let flat = |v: DVec3| DVec3::new(v.x, v.y, 0.0);
        let dest_inside = in_cylinder(o, dest, radius - 8.0, height - 8.0);
        let edge_first = dest_inside && flat(loc - o.center).length() > flat(loc - dest).length();
        if edge_first {
            let out = flat(dest - o.center).normalize_or_zero() * (o.radius + radius);
            goal = if out == DVec3::ZERO { loc } else { DVec3::new(o.center.x + out.x, o.center.y + out.y, dest.z) };
        } else {
            let to_obstacle = yaw_units(o.center - loc);
            let to_dest = yaw_units(dest - loc);
            let swing = if a.turn < 0 { to_obstacle - to_dest } else { to_dest - to_obstacle }.rem_euclid(65536);
            if dest_inside || !(16384..=32768).contains(&swing) {
                let side = to_obstacle + if a.turn < 0 { -16384 } else { 16384 };
                let r = side as f64 / 65536.0 * std::f64::consts::TAU;
                goal = loc + DVec3::new(r.cos(), r.sin(), 0.0) * 400.0;
            } else {
                a.turn = 0;
            }
        }
    }
    if a.turn == 0 && a.give_up_t > 0.0 {
        // Recently steering: keep the side for a moment (the obstacle may still be in the way).
        a.turn = old;
        a.cleared = true;
    } else if a.turn != 0 {
        a.give_up_t = 1.5;
    }
    if a.turn == 0 {
        *a = Avoid { bump_t: a.bump_t, ..Avoid::default() };
        return wish;
    }
    let dir = DVec3::new(goal.x - loc.x, goal.y - loc.y, 0.0).normalize_or_zero();
    if dir == DVec3::ZERO {
        return DVec3::new(0.0, 0.0, wish.z);
    }
    dir * speed + DVec3::new(0.0, 0.0, wish.z)
}

pub(super) fn in_cylinder(c: &Cylinder, p: DVec3, extra_r: f64, extra_h: f64) -> bool {
    let d = p - c.center;
    (d.x * d.x + d.y * d.y).sqrt() <= c.radius + extra_r && d.z.abs() <= c.height + extra_h
}

/// The bump that starts (or re-aims) going round: see `steer_round`.
pub(super) fn bumped_into(npc: &mut Npc, blockers: &[Cylinder], player: Option<&Cylinder>, loc: DVec3, wish: DVec3) {
    let a = &mut npc.avoid;
    let Some(body) = npc.body.as_ref() else { return };
    if body.physics != imsim_core::movement::Physics::Walking || DVec3::new(wish.x, wish.y, 0.0).length_squared() < 1e-6 {
        return;
    }
    if a.turn != 0 && a.bump_t > 0.0 {
        return;
    }
    let me = npc.blocker;
    // Hits name a blocker by its place in the list; the extras swept after it start with the player (when alive).
    let n = blockers.len();
    let Some((key, o)) = body.bumped.iter().find_map(|&b| {
        let key = if b == n && player.is_some() { AVOID_PLAYER } else { b };
        avoid_cylinder(blockers, player, key).map(|c| (key, c))
    }) else {
        return;
    };
    if a.turn == 0 {
        let off = (yaw_units(wish) - yaw_units(o.center - loc)).rem_euclid(65536);
        let off = if off > 32767 { off - 65536 } else { off };
        (a.turn, a.next) = if off < 0 { (-1, 1) } else { (1, -1) };
        a.cleared = false;
        if env_on!("DXVIEW_AVOIDLOG") {
            println!("AVOID blocker {} goes {} round {}", me, if a.turn < 0 { "left" } else { "right" }, if key == AVOID_PLAYER { "the player".to_string() } else { format!("blocker {key}") });
        }
    }
    if a.bump_t <= 0.0 {
        a.bump_t = 0.2;
        a.actor = Some(key);
        a.cleared = false;
        // Going round a pawn that is going round us: take the same side it took.
        if let Some((their, Some(theirs))) = turn_of(key) {
            if theirs == me && their != 0 && their != a.turn {
                a.turn = their;
                if a.next != 0 {
                    a.next = -their;
                }
            }
        }
    }
}

pub(super) fn target_pos(t: Target, player_center: DVec3, list: &[Cylinder]) -> DVec3 {
    match t {
        Target::Player => player_center,
        Target::Pawn(b) => list[b].center,
    }
}

pub(super) fn eye_of(c: &Cylinder) -> DVec3 {
    c.center + DVec3::new(0.0, 0.0, c.height * 0.8)
}

// native: Pawn.TurnTo
// native: Pawn.TurnToward
// native: Pawn.physicsRotation (deviation: yaw only; pawns stay upright, the original also levels pitch within MaxPitch)
// native: Actor.fixedTurn
// Spec (our words): each tick a pawn's yaw moves toward the one it wants by at most RotationRate.Yaw x dt, the short
// way round the circle, and stops exactly on it.
pub(super) fn turn_toward(yaw: f64, want: f64, max_step: f64) -> f64 {
    let mut d = (want - yaw) % std::f64::consts::TAU;
    if d > std::f64::consts::PI {
        d -= std::f64::consts::TAU;
    }
    if d < -std::f64::consts::PI {
        d += std::f64::consts::TAU;
    }
    yaw + d.clamp(-max_step, max_step)
}

pub(super) fn flat_dist(a: DVec3, b: DVec3) -> f64 {
    DVec3::new(a.x - b.x, a.y - b.y, 0.0).length()
}
