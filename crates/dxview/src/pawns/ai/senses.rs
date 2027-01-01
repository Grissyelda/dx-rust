//! Sight and hearing: who a pawn can see, how well, and whom it takes for an enemy.

use super::*;

/// Every 0.1 s with a weapon: CheckEnemyPresence (sight of enemies, the readiness to attack, CheckCycle) and the
/// surprise / seeking that follows.
/// uc: ScriptedPawn.CheckEnemyPresence, ScriptedPawn.CheckCycle, ScriptedPawn.HandleSighting, ScriptedPawn.UpdateActorVisibility, ScriptedPawn.ComputeActorVisibility, ScriptedPawn.Attacking.Tick, ScriptedPawn.Fleeing.Tick
pub(super) fn sight_check(npc: &mut Npc, cx: &SightCx) {
    let SightCx { senses, blockers, ph, player, plight, my_eye, now, player_center, check_other, check_player, stunned_now } = *cx;
    let pawns = senses.pawns;
    let sees = |center: DVec3, height: f64, check_dir: bool, other: Option<usize>| senses.sees(center, height, check_dir, other);
    let valid_enemy = |npc: &Npc, t: Target| senses.valid_enemy(npc, t);
    // CheckEnemyPresence runs for armed and unarmed pawns alike (bLookingForEnemy): an unarmed one that sees an
    // enemy raises the alarm or flees.
    if npc.think <= 0.0 && !stunned_now && (npc.weapon.is_some() || npc.hates("Player") || !npc.arsenal.is_empty()) {
        npc.think = 0.1;
        let period = std::mem::take(&mut npc.cycle);
        if matches!(npc.state, NpcState::Idle | NpcState::Seeking) && npc.react_presence {
            // CheckEnemyPresence: the nearest enemy in view. The player counts for how visible they are
            // (light and movement, faded with distance, against VisibilityThreshold); other pawns are seen at once.
            let mut cand: Option<(Target, DVec3, f64, f32)> = None;
            // bHateCarcass: the alliance that killed a friend is hated on sight for 15 s (PotentialEnemyAlliance).
            let potential_player = npc
                .potential_enemy
                .as_ref()
                .is_some_and(|(a, _)| a == "Player")
                && !ph.dead;
            // Achievements (Section 9 Methods / Automotonophobia): the cloak or radar transparency hiding the
            // player from a pawn looking right at him.
            if check_player
                && valid_enemy(npc, Target::Player)
                && crate::abilities::invisible_to(npc.hp_body.robot, ph.camo)
                && (crate::abilities::aug_active("AugCloak") || crate::abilities::aug_active("AugRadarTrans"))
                && sees(player_center, player.params.height, true, None).is_some()
            {
                crate::achievements::hidden_in_view(npc.hp_body.robot);
            }
            if check_player
                && (valid_enemy(npc, Target::Player) || potential_player)
                && !crate::abilities::invisible_to(npc.hp_body.robot, ph.camo)
            {
                if let Some(d) = sees(player_center, player.params.height, true, None) {
                    if potential_player && !npc.hates("Player") {
                        npc.alliances.agitate("Player", 1.0);
                        npc.potential_enemy = None;
                    }
                    // (An overhaul: what the player has learned makes him harder to see.)
                    let limit = if crate::scripts::wits::on() {
                        crate::scripts::wits::threshold(&spotter(npc, senses, my_eye, Target::Player, player_center), npc.vis_threshold, player.crouched)
                    } else {
                        npc.vis_threshold
                    };
                    let vis = crate::stealth::sight_visibility(
                        crate::smartai::player_vis(
                            crate::stealth::player_visibility(plight, player.body.velocity),
                            plight.brightness,
                            d,
                            player.crouched,
                            player.body.velocity.truncate().length(),
                        ),
                        d,
                        npc.sight_radius,
                        limit,
                    );
                    if vis > 0.0 {
                        cand =
                            Some((Target::Player, player_center, d, vis + npc.vis_threshold));
                    }
                }
            }
            for p in pawns.iter().filter(|_| check_other) {
                let potential = !p.dead
                    && npc
                        .potential_enemy
                        .as_ref()
                        .is_some_and(|(a, _)| a.eq_ignore_ascii_case(&p.alliance));
                if !valid_enemy(npc, Target::Pawn(p.blocker)) && !potential {
                    continue;
                }
                if potential
                    && sees(
                        blockers.list[p.blocker].center,
                        blockers.list[p.blocker].height,
                        true,
                        Some(p.blocker),
                    )
                    .is_some()
                {
                    npc.alliances.agitate(&p.alliance.clone(), 1.0);
                    npc.potential_enemy = None;
                }
                if !valid_enemy(npc, Target::Pawn(p.blocker)) {
                    continue;
                }
                let c = blockers.list[p.blocker];
                let d = (c.center - my_eye).length();
                if cand.is_none_or(|(_, _, bd, _)| d < bd) {
                    if let Some(seen_d) = sees(c.center, c.height, true, Some(p.blocker)) {
                        // Multiplayer: another player's body is seen as the player is (his light, movement,
                        // crouching, camo); other pawns at once.
                        match p.net_player.and_then(|id| net_body_vis(npc, id, seen_d)) {
                            Some(v) if v > 0.0 => cand = Some((Target::Pawn(p.blocker), c.center, d, v + npc.vis_threshold)),
                            Some(_) => {}
                            None => cand = Some((Target::Pawn(p.blocker), c.center, d, 100000.0)),
                        }
                    }
                }
            }
            // CheckCycle: readiness climbs at up to 2/s (full view) or as slow as 1/4.5 s (barely visible), holds
            // for 3 s after losing sight, then decays over 4 s.
            match cand {
                None => {
                    npc.sustain -= period;
                    if npc.sustain <= 0.0 {
                        npc.sustain = 0.0;
                        npc.readiness = (npc.readiness - period / 4.0).max(0.0);
                    }
                }
                Some((t, pos, d, cum)) => {
                    npc.sustain = 3.0;
                    let c = (cum * 2.0).clamp(0.5 / 4.5, 1.0);
                    npc.readiness += c * period / 0.5 * crate::smartai::rise_mult(npc, d);
                    if npc.readiness >= 1.0 {
                        npc.begin_attack(t, pos, now);
                    } else if npc.readiness >= npc.sight_pct {
                        // HandleSighting.
                        if npc.state == NpcState::Idle && crate::scripts::wits::attacks_on_sight(&spotter(npc, senses, my_eye, t, pos)) == Some(true) {
                            startle(npc, t, pos, now);
                        } else if npc.state == NpcState::Idle {
                            npc.set_seek_location(pos, SeekKind::Sight, false);
                            npc.enter_seeking();
                        } else if now - npc.last_seen > 2.0 {
                            npc.reseek(pos, SeekKind::Sight);
                        }
                    }
                }
            }
        } else if matches!(
            npc.state,
            NpcState::Attacking | NpcState::Surprised(_) | NpcState::Fleeing
        ) {
            // UpdateActorVisibility in combat: lighting no longer matters, nor which way we face.
            if let Some(t) = npc.target {
                let (c, h, other) = match t {
                    Target::Player => (player_center, player.params.height, None),
                    Target::Pawn(b) => {
                        (blockers.list[b].center, blockers.list[b].height, Some(b))
                    }
                };
                // A player's body under thermoptic camo is as hidden as the player would be.
                let net_camo = other
                    .and_then(|b| senses.snap_of(b))
                    .and_then(|p| p.net_player)
                    .and_then(crate::netplay::body_state)
                    .is_some_and(|(_, _, camo)| camo);
                if (valid_enemy(npc, t) || (npc.state == NpcState::Fleeing && npc.fear_flee))
                    && !(t == Target::Player
                        && crate::abilities::invisible_to(npc.hp_body.robot, ph.camo))
                    && !net_camo
                    && sees(c, h, false, other).is_some()
                {
                    npc.last_seen = now;
                    npc.last_pos = c;
                }
            }
        }
    }
}

/// This pawn as an overhaul's rules see it, watching `t` at `pos`.
fn spotter<'a>(npc: &'a Npc, senses: &'a Senses, eye: DVec3, t: Target, pos: DVec3) -> crate::scripts::wits::Fighter<'a> {
    let mut f = fighter(npc, senses.class, eye);
    f.state = npc.state.script_name();
    f.player = t == Target::Player;
    f.enemy = pos;
    f
}

/// This pawn as an overhaul's rules see it, with no enemy yet.
pub(super) fn fighter<'a>(npc: &'a Npc, class: &'a str, center: DVec3) -> crate::scripts::wits::Fighter<'a> {
    crate::scripts::wits::Fighter {
        class,
        actor: npc.actor,
        center,
        yaw: npc.yaw,
        state: "Attacking",
        weapon: npc.weapon.as_ref().map(|w| w.class.as_str()),
        rounds: npc.weapon_ammo().map(|n| n as i32),
        crouching: npc.crouching,
        crouch_left: npc.crouch_timer,
        can_crouch: npc.can_crouch,
        in_water: false,
        defend_home: npc.defend_home,
        home_extent: npc.home_extent,
        timeout: npc.enemy_timeout,
        fire_timer: npc.fire_timer,
        health: npc.hp_body.health,
        parts: npc.hp_body.parts,
        unseen: 0.0,
        weapon_timer: npc.weapon_timer,
        player: false,
        enemy_class: "ScriptedPawn",
        enemy: npc.last_pos,
        enemy_vel: DVec3::ZERO,
        enemy_falling: false,
        clear: false,
    }
}

/// The player's steps, too quiet to hear for sure: under an overhaul a few of them make a guard wary.
fn wary(npc: &mut Npc, n: &Noise, loud: f32, senses: &Senses, eye: DVec3, player: DVec3, now: f32) {
    if n.kind != NoiseKind::Loud || n.maker != Some(Target::Player) || npc.state != NpcState::Idle || npc.hp_body.robot || npc.animal {
        return;
    }
    if loud <= 0.0 || now - npc.last_rendered >= 5.0 || !senses.valid_enemy(npc, Target::Player) || senses.sees(n.pos, 40.0, false, None).is_none() {
        return;
    }
    use crate::scripts::wits::{footstep, Heard};
    match footstep(&spotter(npc, senses, eye, Target::Player, player), loud, npc.hear_threshold) {
        Some(Heard::Attack) => startle(npc, Target::Player, player, now),
        Some(Heard::Look) => {
            npc.set_seek_location(n.pos, SeekKind::Sound, false);
            npc.enter_seeking();
        }
        _ => {}
    }
}

/// It attacks without a moment's surprise.
fn startle(npc: &mut Npc, t: Target, pos: DVec3, now: f32) {
    npc.reaction = 1.0;
    npc.begin_attack(t, pos, now);
}

/// Multiplayer: how visible another player's body is to this pawn, by the rules used for the player here
/// (stealth::player_visibility on his light and speed, Smarter AI's darkness rule, crouching, thermoptic camo),
/// from what his own game reports. None = nothing reported yet: seen at once, as any pawn.
pub(super) fn net_body_vis(npc: &Npc, id: u8, dist: f64) -> Option<f32> {
    let light = crate::netplay::body_light(id)?;
    let (crouched, speed, camo) = crate::netplay::body_state(id).unwrap_or((false, 0.0, false));
    if camo {
        return Some(0.0);
    }
    // stealth::player_visibility: light plus a little for moving.
    let sp = (speed / 320.0).min(1.5);
    let base = (light + 0.15 * sp * sp).clamp(0.0, 1.0);
    let vis = crate::smartai::player_vis(base, light, dist, crouched, speed as f64);
    Some(crate::stealth::sight_visibility(vis, dist, npc.sight_radius, npc.vis_threshold))
}

/// Hearing (ScriptedPawn's HearNoise / HandleLoudNoise): what this pawn makes of the noises heard since last frame.
/// uc: ScriptedPawn.HandleShot, ScriptedPawn.HandleLoudNoise, ScriptedPawn.HandleDistress, ScriptedPawn.LoudNoiseScore, ScriptedPawn.DistressScore
// native: Pawn.AICanHear
// native: Actor.AISetEventCallback
pub(super) fn hear_noises(npc: &mut Npc, cx: &HearCx) {
    let HearCx { senses, lvl, blockers, heard, lf, my_eye, now, player_center, stunned_now } = *cx;
    let sees = |center: DVec3, height: f64, check_dir: bool, other: Option<usize>| senses.sees(center, height, check_dir, other);
    let valid_enemy = |npc: &Npc, t: Target| senses.valid_enemy(npc, t);
    let snap_of = |b: usize| senses.snap_of(b);
    let alliance_of = |t: Target| senses.alliance_of(t);
    let wits = crate::scripts::wits::on();
    if !stunned_now {
        for n in heard {
            if n.maker == Some(Target::Pawn(npc.blocker)) {
                continue;
            }
            let loud = crate::stealth::hear(lvl, my_eye, n);
            if loud < npc.hear_threshold {
                if wits && lf.loud_noise && npc.react_loud {
                    wary(npc, n, loud, senses, my_eye, player_center, now);
                }
                continue;
            }
            // AISetEventCallback('WeaponFire' / 'Distress', ..., bCheckVisibility, bCheckDir, , bCheckLOS): a shot or a
            // cry for help only counts if this pawn can see where it came from and is facing that way. Anything
            // else heard through walls is a LoudNoise, which only sends it to look.
            if matches!(n.kind, NoiseKind::WeaponFire | NoiseKind::Distress) {
                let other = match n.maker {
                    Some(Target::Pawn(b)) => Some(b),
                    _ => None,
                };
                if sees(n.pos, 40.0, true, other).is_none() {
                    continue;
                }
            }
            match n.kind {
                NoiseKind::WeaponFire => {
                    // HandleShot: React, Fear, Hate.
                    if !(lf.shot && (npc.react_shot || npc.fear_shot || npc.hate_shot)) {
                        continue;
                    }
                    let Some(t) = n.instigator else { continue };
                    if t == Target::Pawn(npc.blocker) {
                        continue;
                    }
                    let alliance = alliance_of(t);
                    if npc.hate_shot {
                        npc.alliances.provoke(&alliance, None);
                    }
                    if npc.fear_shot {
                        npc.fear.increase(1.0, 0.0);
                    }
                    let pos = target_pos(t, player_center, &blockers.list);
                    if valid_enemy(npc, t) {
                        npc.handle_enemy(t, pos, now, now);
                    } else if npc.fear_shot && npc.fear.fearful() {
                        npc.flee_from(t, pos, now, true);
                    } else if t == Target::Player {
                        npc.react_to_futz();
                    }
                }
                NoiseKind::Loud => {
                    // HandleLoudNoise (LoudNoiseScore culls anything not made by an enemy): go and look.
                    if !(lf.loud_noise && npc.react_loud) {
                        continue;
                    }
                    // (HandleLoudNoise needs no weapon.)
                    if let Some(t) = n.instigator {
                        if valid_enemy(npc, t) {
                            let at = target_pos(t, player_center, &blockers.list);
                            if wits && npc.state == NpcState::Idle && crate::scripts::wits::hears(&spotter(npc, senses, my_eye, t, at)) == Some(crate::scripts::wits::Heard::Attack) {
                                startle(npc, t, at, now);
                            } else if npc.state == NpcState::Idle {
                                npc.set_seek_location(n.pos, SeekKind::Sound, false);
                                npc.enter_seeking();
                            } else if now - npc.last_seen > 2.0 {
                                npc.reseek(n.pos, SeekKind::Sound);
                            }
                        }
                    }
                }
                NoiseKind::Alert => {
                    if !(lf.loud_noise && npc.react_loud) || npc.weapon.is_none() {
                        continue;
                    }
                    if n.maker == Some(Target::Pawn(npc.blocker)) {
                        continue;
                    }
                    // Only people who'd fight the player go to look: a pot thrown in UNATCO HQ sent Manderley
                    // downstairs, away from the desk his briefing needs.
                    if !npc.hates("Player") {
                        continue;
                    }
                    if npc.state == NpcState::Idle {
                        npc.set_seek_location(n.pos, SeekKind::Sound, false);
                        npc.enter_seeking();
                    } else if npc.state == NpcState::Seeking && now - npc.last_seen > 2.0 {
                        npc.reseek(n.pos, SeekKind::Sound);
                    }
                }
                NoiseKind::Distress => {
                    // HandleDistress: a friend in trouble who has seen their attacker.
                    if !(lf.distress && (npc.hate_distress || npc.react_distress || npc.fear_distress)) {
                        continue;
                    }
                    let Some(Target::Pawn(d)) = n.maker else {
                        continue;
                    };
                    let Some(victim) = snap_of(d) else { continue };
                    let Some(foe) = victim.target else { continue };
                    if foe == Target::Pawn(npc.blocker) {
                        continue;
                    }
                    // DistressScore: only friends' cries count (anyone's for bFearDistress).
                    let friend = npc.friendly(&victim.alliance);
                    if !friend && !npc.fear_distress {
                        continue;
                    }
                    if npc.fear_distress {
                        npc.fear.increase(1.0, 0.0);
                    }
                    let foe_pos = target_pos(foe, player_center, &blockers.list);
                    let mut attacking = false;
                    if friend && now - victim.last_seen <= victim.enemy_timeout {
                        if npc.hate_distress {
                            npc.alliances.provoke(&alliance_of(foe), Some(1.0));
                        }
                        if valid_enemy(npc, foe) && (npc.react_distress || npc.hate_distress) {
                            npc.handle_enemy(foe, foe_pos, victim.last_seen, now);
                            attacking = true;
                        }
                    }
                    if !attacking && npc.fear_distress && npc.fear.fearful() {
                        npc.flee_from(foe, foe_pos, now, true);
                    }
                }
            }
        }
    }
}

/// Who to fight (FindBestEnemy / CheckEnemyParams): every enemy within 2000 (and the current one unless `ignore_current`)
/// is weighed by threat - the player 2 with a weapon in hand else 1; a pawn 3 sounding an alarm, 2 attacking this pawn,
/// 1 attacking someone else or armed, else 0 - then by distance (robots count as half as far, the current enemy as
/// three quarters). A candidate takes the place of the best so far when there is none yet, when it's a bigger
/// threat, or when it's nearer (the original's order: a nearer lesser threat still wins); a new one must be in plain
/// view (cylinder and line of sight, any direction), and one hidden by camo doesn't count unless it's the current
/// enemy. None when nobody qualifies.
/// uc: ScriptedPawn.FindBestEnemy, ScriptedPawn.CheckEnemyParams, ScriptedPawn.ReadyForNewEnemy
pub(super) fn find_best_enemy(npc: &Npc, cx: &ActCx, ignore_current: bool) -> Option<(Target, DVec3)> {
    let senses = cx.senses;
    let me = cx.me.center;
    let cur = npc.target;
    let mut best: Option<(Target, DVec3, u8, f64)> = None;
    let mut weigh = |t: Target, pos: DVec3, height: f64, robot: bool, threat: u8, hidden: bool| {
        if !senses.valid_enemy(npc, t) || (hidden && cur != Some(t)) {
            return;
        }
        let mut dist = (pos - me).length();
        if robot {
            dist *= 0.5;
        }
        if cur == Some(t) {
            dist *= 0.75;
        }
        let replace = match best {
            None => true,
            Some((_, _, bt, bd)) => bt < threat || bd > dist,
        };
        let other = match t {
            Target::Pawn(b) => Some(b),
            Target::Player => None,
        };
        if replace && (cur == Some(t) || senses.sees(pos, height, false, other).is_some()) {
            best = Some((t, pos, threat, dist));
        }
    };
    let player_hidden = crate::abilities::invisible_to(npc.hp_body.robot, cx.ph.camo);
    let player_threat = if crate::perks::in_hand().is_some() { 2 } else { 1 };
    let consider = |t: Target, weigh: &mut dyn FnMut(Target, DVec3, f64, bool, u8, bool)| match t {
        Target::Player => {
            if (cx.player_center - me).length() <= 2000.0 || cur == Some(t) {
                weigh(t, cx.player_center, cx.player.params.height, false, player_threat, player_hidden);
            }
        }
        Target::Pawn(b) => {
            let Some(p) = senses.snap_of(b) else { return };
            if p.dead || ((p.pos - me).length() > 2000.0 && cur != Some(t)) {
                return;
            }
            let threat = match p.combat {
                2 if p.target == Some(Target::Pawn(npc.blocker)) => 2,
                2 => 1,
                c => c,
            };
            weigh(t, p.pos, p.height, p.robot, threat, false);
        }
    };
    if !ignore_current {
        if let Some(t) = cur {
            consider(t, &mut weigh);
        }
    }
    // (Everyone else: the enemy it has was weighed above, or is the one it just gave up on.)
    if cur != Some(Target::Player) {
        consider(Target::Player, &mut weigh);
    }
    for p in senses.pawns {
        if p.blocker != npc.blocker && cur != Some(Target::Pawn(p.blocker)) {
            consider(Target::Pawn(p.blocker), &mut weigh);
        }
    }
    best.map(|(t, pos, _, _)| (t, pos))
}

/// One pawn's senses this frame (AICanSee and its alliance checks), shared by npc_system and its parts.
pub(super) struct Senses<'a> {
    pub(super) world: &'a World<'a>,
    pub(super) pawns: &'a [Snap],
    pub(super) my_eye: DVec3,
    pub(super) radius: f64,
    pub(super) facing: DVec3,
    pub(super) sight_radius: f64,
    pub(super) fov_cos: f64,
    pub(super) vfov_tan: f64,
    pub(super) min_ang_tan: f64,
    pub(super) player_radius: f64,
    pub(super) player_dead: bool,
    /// The class of the pawn whose senses they are.
    pub(super) class: &'a str,
}

impl Senses<'_> {
    pub(super) fn snap_of(&self, b: usize) -> Option<&Snap> {
        self.pawns.iter().find(|p| p.blocker == b)
    }

    /// GetPawnAllianceType == Hostile: either side hostile to the other's alliance.
    pub(super) fn hostile(&self, npc: &Npc, t: Target) -> bool {
        match t {
            Target::Player => npc.hates("Player"),
            Target::Pawn(b) => self.snap_of(b).is_some_and(|p| npc.hates(&p.alliance) || p.alliances.hostile_to(&npc.alliance)),
        }
    }

    /// AICanSee: within SightRadius, inside the field of view (when checked), and a clear line from the eyes to the
    /// head, middle or feet. Returns the distance.
    /// With the direction checked (a first sighting: bCheckDir + bCheckCylinder) the view is a cone AIHorizontalFov
    /// wide and AIHorizontalFov / AspectRatio high, looking level - a pawn doesn't see someone on a ledge high above
    /// it or right below - and the target has to look at least AngularResolution across (MinAngularSize).
    // native: Pawn.LineOfSightTo
    // native: Pawn.CanSee
    // native: ScriptedPawn.AICanSee
    pub(super) fn sees(&self, center: DVec3, height: f64, check_dir: bool, other: Option<usize>) -> Option<f64> {
        let my_eye = self.my_eye;
        let dist = (center - my_eye).length();
        if dist > self.sight_radius {
            return None;
        }
        let near = dist <= self.radius + 8.0;
        let flat_v = DVec3::new(center.x - my_eye.x, center.y - my_eye.y, 0.0);
        let flat_len = flat_v.length();
        let flat = flat_v.normalize_or_zero();
        if check_dir && !near && flat.dot(self.facing) < self.fov_cos {
            return None;
        }
        if check_dir && !near {
            let radius = match other {
                Some(b) => self.world.blockers.get(b).map_or(self.player_radius, |c| c.radius),
                None => self.player_radius,
            };
            if radius < dist * self.min_ang_tan {
                return None;
            }
        }
        let clear = [height * 0.8, 0.0, -height * 0.8].iter().any(|&dz| {
            let p = center + DVec3::new(0.0, 0.0, dz);
            if check_dir && !near && (p.z - my_eye.z).abs() > flat_len * self.vfov_tan {
                return false;
            }
            let h = self.world.sight(my_eye, p, DVec3::splat(1.0));
            h.fraction >= 0.999 || (other.is_some() && h.actor == other)
        });
        clear.then_some(dist)
    }

    /// A living enemy: the player (not dead, hated) or another living pawn of a hostile alliance.
    // native: ScriptedPawn.IsValidEnemy
    pub(super) fn valid_enemy(&self, npc: &Npc, t: Target) -> bool {
        match t {
            Target::Player => !self.player_dead && npc.hates("Player"),
            // Optional Fixes: an EMP-disabled robot is never taken as an enemy (SetEnemy / CheckCycle).
            Target::Pawn(b) => {
                b != npc.blocker
                    // A pawn in a conversation is ignored (Conversation / FirstPersonConversation BeginState:
                    // MakePawnIgnored; SetEnemy refuses an ignored target).
                    && self.snap_of(b).is_some_and(|p| !p.dead && !p.talking && !(p.disabled && crate::optfixes::fixes()))
                    && self.hostile(npc, t)
            }
        }
    }

    // uc: ScriptedPawn.MakePawnIgnored
    // native: ScriptedPawn.GetPawnAllianceType
    pub(super) fn alliance_of(&self, t: Target) -> String {
        match t {
            Target::Player => "Player".to_string(),
            Target::Pawn(b) => self.snap_of(b).map(|p| p.alliance.clone()).unwrap_or_default(),
        }
    }
}

/// What `sight_check` reads.
#[derive(Clone, Copy)]
pub(super) struct SightCx<'a> {
    pub(super) senses: &'a Senses<'a>,
    pub(super) blockers: &'a Blockers,
    pub(super) ph: &'a PlayerHealth,
    pub(super) player: &'a Player,
    pub(super) plight: &'a crate::stealth::PlayerLight,
    pub(super) my_eye: DVec3,
    pub(super) now: f32,
    pub(super) player_center: DVec3,
    pub(super) check_other: bool,
    pub(super) check_player: bool,
    pub(super) stunned_now: bool,
}

/// What `hear_noises` reads.
#[derive(Clone, Copy)]
pub(super) struct HearCx<'a> {
    pub(super) senses: &'a Senses<'a>,
    pub(super) lvl: &'a dx_level::Level,
    pub(super) blockers: &'a Blockers,
    pub(super) heard: &'a [Noise],
    pub(super) lf: &'a imsim_core::reactions::LookingFor,
    pub(super) my_eye: DVec3,
    pub(super) now: f32,
    pub(super) player_center: DVec3,
    pub(super) stunned_now: bool,
}
