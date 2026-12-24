//! Blades, batons and what they hit.

use super::*;

/// A hand-to-hand blow at the HandToHandAttack notify (TraceFire along the view out to MaxRange): birds, the level
/// (breakable movers only get marked), decorations and pawns (GMDX Piercing against bots and security), the hit
/// sounds by what it met; and the Melee Sweeps An Arc enhancement.
// uc: DeusExWeapon.HandToHandAttack (TraceFire with perfect accuracy at the notify)
// uc: DeusExWeapon.OwnerHandToHandAttack (the owner's animation notify fires the blow)
pub(super) fn melee_blow(stats: &WeaponStats, cx: &mut ShotCx, eye: DVec3, fw: DVec3, dmg_type: Option<&'static str>) {
    // The Nameless Mod's fists: the glove worn sets the blow (trestkon.rs), and a punch presses a button.
    let fist = stats.class.eq_ignore_ascii_case("WeaponFists") && crate::trestkon::active() && dmg_type.is_none();
    let glove;
    let (stats, fist_mult, dmg_type) = if fist {
        let (m, t) = crate::trestkon::fist_hit();
        let mut g = stats.clone();
        g.penetrating = crate::trestkon::fist_penetrating();
        glove = g;
        crate::trestkon::note_punch();
        (&glove, m, Some(t))
    } else {
        (stats, 1.0, dmg_type)
    };
    let range = stats.max_range as f64;
    let dmg_type = dmg_type.unwrap_or_else(|| stats.damage_type(stats.ammo_class.as_deref()));
    let base_dmg = stats.hit_damage * stats.damage_mult() * fist_mult;
    let world = World { level: cx.level, blockers: cx.blockers, ignore: None, pushable: None, movers: Some(cx.movers) };
    let hit = world.trace(eye, eye + fw * range, DVec3::splat(0.5));
    let bird = crate::critters::trace_birds(eye, eye + fw * range).filter(|b| b.1 < hit.fraction);
    if let Some((b, _)) = bird {
        crate::critters::hit_bird(b, base_dmg);
        if let Some(s) = &stats.snd.misc[0] {
            crate::sound::play_player(s, 1.0, 1024.0);
        }
        return;
    }
    if hit.fraction < 1.0 {
        melee_hit(stats, cx, &hit, eye, fw, base_dmg, dmg_type);
    }
    // Enhancement (Melee Sweeps An Arc, setting MeleeArc): the blow also catches whatever stands within 25 degrees
    // either side of the aim (traces at 12.5 and 25 degrees), each thing once, at three quarters damage.
    if setting!("MeleeArc") <= 0.5 {
        return;
    }
    let mut done: Vec<usize> = hit.actor.into_iter().collect();
    let dmg = base_dmg * 0.75;
    for deg in [12.5f64, -12.5, 25.0, -25.0] {
        let (s, c) = deg.to_radians().sin_cos();
        let d = DVec3::new(fw.x * c - fw.y * s, fw.x * s + fw.y * c, fw.z).normalize();
        let side = world.trace(eye, eye + d * range, DVec3::splat(0.5));
        let Some(b) = side.actor.filter(|b| side.fraction < 1.0 && !done.contains(b)) else { continue };
        done.push(b);
        let at = eye + d * range * side.fraction;
        let props = &cx.level.actors[cx.blockers[b].actor].props;
        if find(props, "GroundSpeed").is_none() {
            cx.deco_hits.push(crate::destruct::DecoHit { blocker: b, damage: dmg, damage_type: dmg_type });
            continue;
        }
        if stats.penetrating && find(props, "EMPHitPoints").is_none() {
            cx.blood.push((at - d, d));
        }
        if let Some(snd) = &stats.snd.misc[0] {
            crate::sound::play_player(snd, 1.0, 1024.0);
        }
        cx.pawn_hits.push(crate::damage::PawnHit { world: false, blocker: b, damage: dmg, damage_type: dmg_type, hit_loc: at, attacker: None, attacker_pos: cx.player_at });
    }
}

/// What the blow along the aim met (melee_blow).
// A melee blow's sound by what it struck: a decoration (Misc3), a pawn (Misc1), breakable glass, a Glass-group wall
// (BulletProofHit), anything else (Misc2).
// uc: DeusExWeapon.SpawnEffectSounds
pub(super) fn melee_hit(stats: &WeaponStats, cx: &mut ShotCx, hit: &imsim_core::movement::Hit, eye: DVec3, fw: DVec3, base_dmg: f32, dmg_type: &'static str) {
    let at = eye + fw * stats.max_range as f64 * hit.fraction;
    if hit.actor.is_none() {
        crate::movers::hit_line(eye, at, base_dmg, dmg_type);
        // TraceHitHandSpawner: only breakable movers get marked by a blow.
        crate::impacts::wall_hit(at, hit.normal, fw, base_dmg, crate::impacts::Source::Weapon { penetrating: stats.penetrating, hand_to_hand: true });
    }
    let props = hit.actor.map(|b| &cx.level.actors[cx.blockers[b].actor].props);
    let pawn = props.is_some_and(|p| find(p, "GroundSpeed").is_some());
    // SpawnEffectSounds: flesh (Misc1), a decoration (Misc3), anything else hard (Misc2); hard world surfaces textured
    // from the Glass group: BulletProofHit.
    let k = if pawn { 0 } else if props.is_some() { 2 } else { 1 };
    let glass = props.is_none() && cx.level.wall_group(at.to_array(), hit.normal.to_array()).is_some_and(|g| g.eq_ignore_ascii_case("Glass"));
    if glass {
        crate::sound::play_player("DeusExSounds.Generic.BulletProofHit", 1.0, 1024.0);
    } else if let Some(s) = &stats.snd.misc[k] {
        crate::sound::play_player(s, 1.0, 1024.0);
    }
    let Some(b) = hit.actor else { return };
    let cls = &cx.level.actors[cx.blockers[b].actor].class;
    if !pawn {
        if props.is_some_and(|p| matches!(find(p, "bOwned"), Some(Value::Bool(true)))) {
            crate::reactions::futz(cx.blockers[b].center);
        }
        cx.deco_hits.push(crate::destruct::DecoHit { blocker: b, damage: base_dmg * crate::perks::piercing_mult(cls, false), damage_type: dmg_type });
        return;
    }
    let robot = props.is_some_and(|p| find(p, "EMPHitPoints").is_some());
    if stats.penetrating && !robot {
        cx.blood.push((at - fw, fw));
    }
    let dmg = base_dmg * crate::perks::piercing_mult(cls, robot);
    legendary_hit(stats, cx, b, dmg, dmg_type, at, robot);
}

/// The player's hit on a pawn, with what a Legendary weapon's attributes add to it (legendary.rs): Pinpoint's
/// 'headstun' point first, the hit itself (doubled against the weapon's sworn enemies), then the attribute's own
/// second hit, and an Explosive round's blast.
// uc: TNMWeapon.ProcessTraceHit
pub(super) fn legendary_hit(stats: &WeaponStats, cx: &mut ShotCx, b: usize, dmg: f32, dmg_type: &'static str, at: DVec3, robot: bool) {
    let mask = stats.legendary;
    let push = |cx: &mut ShotCx, damage: f32, damage_type: &'static str| {
        cx.pawn_hits.push(crate::damage::PawnHit { world: false, blocker: b, damage, damage_type, hit_loc: at, attacker: None, attacker_pos: cx.player_at });
    };
    if mask == 0 {
        push(cx, dmg, dmg_type);
        return;
    }
    let a = &cx.level.actors[cx.blockers[b].actor];
    let t = crate::legendary::Target {
        class: &a.class,
        robot,
        augmented: matches!(find(&a.props, "bAugmented"), Some(Value::Bool(true))),
        health: None,
    };
    let s = crate::legendary::player();
    if crate::legendary::pinpoint(mask) {
        push(cx, 1.0, "headstun");
    }
    let dmg = dmg * crate::legendary::target_mult(mask, &t, s);
    crate::legendary::messy_hit(mask, b);
    push(cx, dmg, dmg_type);
    if let Some((d, ty)) = crate::legendary::extra_hit(mask, &t, s, dmg, stats.hit_damage) {
        push(cx, d, ty);
    }
    crate::legendary::blast(mask, at, dmg, stats.damage_mult_plain());
}
