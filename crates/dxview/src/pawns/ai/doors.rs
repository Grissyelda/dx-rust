//! Pawns and doors: opening, waiting, stepping out of the leaf's way.

use super::*;

/// State OpeningDoor: back off out of the door's swing (StrafeTo(destLoc)), frob it (before backing up when it
/// doesn't encroach, after when it does), then wait for it to finish opening (StopWaiting) or 5 s. Returns the move
/// (wish, running) while it has one.
/// uc: ScriptedPawn.OpeningDoor:BeginHitNormal, ScriptedPawn.OpeningDoor:DoorOpened, ScriptedPawn.OpeningDoor.StopWaiting
pub(super) fn door_wait_step(npc: &mut Npc, lvl: &dx_level::Level, mv: &Movers, dt: f32, deco_at: DVec3) -> Option<(DVec3, bool)> {
    let here = npc.body.as_ref().map_or(deco_at, |b| b.location);
    let dw = npc.door.as_mut()?;
    dw.t += dt;
    let to = DVec3::new(dw.back_to.x - here.x, dw.back_to.y - here.y, 0.0);
    let backing = !dw.frobbed || dw.encroaches && dw.t < 2.0;
    if backing && to.length() > 6.0 && dw.t < 2.0 {
        return Some((to.normalize_or_zero(), true));
    }
    let finished = if !dw.frobbed {
        dw.frobbed = true;
        dw.t = 0.0;
        !frob_door(lvl, mv, dw.mover, npc.blocker)
    } else {
        let rt = &mv.rt[dw.mover];
        // FinishNotify -> StopWaiting once the door is at rest open; Sleep(5) otherwise.
        (dw.t > 0.3 && !rt.interpolating && rt.key_num > 0) || dw.t > 5.0 || rt.destroyed
    };
    if finished {
        npc.door = None;
        npc.stall = 0.0;
        npc.route = None;
    }
    Some((DVec3::ZERO, false))
}

/// HitWall -> CheckOpenDoor: walking into a mover. Glass that isn't a door gets broken (TakeDamage 200); a door (more
/// than one key and bIsDoor) is opened - by its button if a decoration triggers it, else by Frob, which lets any
/// pawn but the player through any door, locked or not.
/// uc: ScriptedPawn.CheckOpenDoor, ScriptedPawn.OpeningDoor.DoorEncroaches
pub(super) fn check_open_door(npc: &mut Npc, lvl: &dx_level::Level, mv: &Movers, moved: DVec3, wish: DVec3) {
    let dir = DVec3::new(wish.x, wish.y, 0.0).normalize_or_zero();
    let ext = DVec3::new(npc.params.radius - 1.0, npc.params.radius - 1.0, npc.params.height - 1.0);
    let mut best: Option<(usize, f64, DVec3)> = None;
    for (i, (info, rt)) in lvl.movers.iter().zip(mv.rt.iter()).enumerate() {
        if rt.destroyed || rt.location.distance(moved) > 1500.0 {
            continue;
        }
        if let Some(h) = crate::movers::trace_mover(info, rt, moved, moved + dir * 6.0, ext) {
            if best.is_none_or(|b| h.fraction < b.1) {
                best = Some((i, h.fraction, h.normal));
            }
        }
    }
    let Some((i, _, normal)) = best else { return };
    let props = &lvl.actors[lvl.movers[i].actor].props;
    let rt = &mv.rt[i];
    let door = is_door(lvl, i);
    let breakable = rt.breakable.unwrap_or(matches!(find(props, "bBreakable"), Some(Value::Bool(true))));
    let ignore_encroach = matches!(find(props, "MoverEncroachType"), Some(Value::Byte(3)));
    if !door {
        if breakable {
            crate::movers::damage_mover(i, 200.0, "Shot");
        }
        return;
    }
    if rt.interpolating || rt.key_num > 0 {
        // Already moving or standing open: wait for it (OpeningDoor's StopWaiting) instead of frobbing again - a
        // second frob toggled the statue's doors shut in the next pawn's face, over and over.
        if rt.interpolating {
            npc.door = Some(DoorWait { mover: i, back_to: moved, t: 0.0, frobbed: true, encroaches: false });
            npc.stall = 0.0;
        }
        return;
    }
    // A pawn frobbed it moments ago: give it time.
    if door_cooling(i) {
        return;
    }
    let back_to = backup_point(lvl, mv, i, moved, normal, npc.params.radius, npc.params.height);
    let mut dw = DoorWait { mover: i, back_to, t: 0.0, frobbed: false, encroaches: !ignore_encroach };
    if !dw.encroaches {
        dw.frobbed = true;
        if !frob_door(lvl, mv, i, npc.blocker) {
            return;
        }
    }
    npc.door = Some(dw);
    npc.stall = 0.0;
    if env_on!("DXVIEW_DOORLOG") {
        println!("DOOR {} opens {} (locked {})", lvl.actors[npc.actor].name, lvl.movers[i].name, rt.locked);
    }
}

/// A new map is going in (loader.rs): this module's state of the map being left.
/// ScriptedPawn.IsDoor: a DeusExMover with more than one keyframe and bIsDoor.
/// uc: ScriptedPawn.IsDoor
pub(super) fn is_door(lvl: &dx_level::Level, i: usize) -> bool {
    lvl.movers[i].num_keys > 1 && lvl.movers[i].is_door
}

/// ScriptedPawn.FrobDoor: a decoration whose Event is the door's Tag (its button) triggers every mover with that tag;
/// otherwise a frobbable door is frobbed, unless another pawn is already waiting on it. False = nothing done.
/// uc: ScriptedPawn.FrobDoor
pub(super) fn frob_door(lvl: &dx_level::Level, mv: &Movers, i: usize, me: usize) -> bool {
    let info = &lvl.movers[i];
    let tag = info.tag.clone();
    let button = !tag.is_empty()
        && lvl.actors.iter().any(|a| {
            find(&a.props, "bPushable").is_some() && crate::devices::name_prop(&a.props, "Event").eq_ignore_ascii_case(&tag)
        });
    if button {
        crate::movers::pawn_door(crate::movers::PawnDoor::Trigger(tag, me));
        return true;
    }
    let rt = &mv.rt[i];
    if rt.frobbable.unwrap_or(info.frobbable) && rt.waiting_pawn.is_none_or(|w| w == me) && !door_cooling(i) {
        // The cool-down covers every like-tagged piece of the door (the statue's doors are four movers).
        if let Ok(mut m) = DOOR_FROBBED.lock() {
            let m = m.get_or_insert_with(std::collections::HashMap::new);
            let now = std::time::Instant::now();
            m.insert(i, now);
            if !tag.is_empty() && tag != "DeusExMover" {
                for (j, o) in lvl.movers.iter().enumerate() {
                    if o.tag == tag {
                        m.insert(j, now);
                    }
                }
            }
        }
        crate::movers::pawn_door(crate::movers::PawnDoor::Frob(i, me));
        return true;
    }
    false
}

/// When a pawn last frobbed each door (mover index): no pawn frobs the same door again within DOOR_COOLDOWN.
pub(super) static DOOR_FROBBED: std::sync::Mutex<Option<std::collections::HashMap<usize, std::time::Instant>>> = std::sync::Mutex::new(None);

pub(super) const DOOR_COOLDOWN: f32 = 3.0;

pub(super) fn door_cooling(i: usize) -> bool {
    DOOR_FROBBED
        .lock()
        .ok()
        .and_then(|m| m.as_ref().and_then(|m| m.get(&i).copied()))
        .is_some_and(|t| t.elapsed().as_secs_f32() < DOOR_COOLDOWN)
}

/// OpeningDoor.FindBackupPoint: inside the door's movement area (grown by our radius + 30), back away along the
/// normal of the door face we walked into until we're out of it (45..700 units) if that way is clear; else stay.
/// The area here is the circle the door sweeps around its pivot.
/// uc: ScriptedPawn.OpeningDoor.FindBackupPoint
pub(super) fn backup_point(lvl: &dx_level::Level, mv: &Movers, i: usize, at: DVec3, normal: DVec3, radius: f64, height: f64) -> DVec3 {
    let info = &lvl.movers[i];
    let reach = info
        .parts
        .iter()
        .flat_map(|p| p.positions.iter())
        .map(|p| (p[0] as f64).hypot(p[1] as f64))
        .fold(0.0f64, f64::max)
        + radius
        + 30.0;
    let c = mv.rt[i].location;
    let n = DVec3::new(normal.x, normal.y, 0.0).normalize_or_zero();
    if n == DVec3::ZERO {
        return at;
    }
    let rel = DVec3::new(at.x - c.x, at.y - c.y, 0.0);
    if rel.length() >= reach {
        return at;
    }
    // |rel + n t| = reach, the root ahead of us.
    let b = rel.dot(n);
    let t = -b + (b * b - (rel.length_squared() - reach * reach)).max(0.0).sqrt();
    let t = t.clamp(45.0, 700.0);
    let to = at + n * t;
    let ext = DVec3::new(radius, radius, height);
    if lvl.collision.trace(at, to, ext).fraction < 1.0 {
        return at;
    }
    to
}
