//! Reactions: to noise, weapons, bodies, alarms, thrown grenades and lasers.

use super::*;

/// This frame's stimuli for every pawn's reactions (gathered once before the pawn loop).
pub(super) struct ReactIn<'a> {
    pub(super) heard: &'a [Noise],
    pub(super) disturbances: &'a [(DVec3, crate::smartai::Disturb)],
    pub(super) stim: &'a crate::reactions::Stimuli,
    pub(super) danger: &'a [(DVec3, f64, Option<usize>)],
}

/// What the reaction steps of `npc_system` read (all shared; their outputs are passed on their own).
#[derive(Clone, Copy)]
pub(super) struct ReactCx<'a> {
    pub(super) senses: &'a Senses<'a>,
    pub(super) lvl: &'a dx_level::Level,
    pub(super) pawns: &'a [Snap],
    pub(super) blockers: &'a Blockers,
    pub(super) player: &'a Player,
    pub(super) lf: &'a imsim_core::reactions::LookingFor,
    pub(super) ins: &'a ReactIn<'a>,
    pub(super) me: Cylinder,
    pub(super) my_eye: DVec3,
    pub(super) now: f32,
    pub(super) dt: f32,
    pub(super) player_center: DVec3,
    pub(super) stunned_now: bool,
    pub(super) player_dead: bool,
}

/// The reaction callbacks in order: disturbances, noises (hear_noises), the player's doings, alarms, bodies,
/// grenades, animal startles, then bleeding and burning.
/// uc: ScriptedPawn.UpdateReactionCallbacks
pub(super) fn reaction_steps(
    npc: &mut Npc,
    cx: &ReactCx,
    alarms: &mut crate::alarms::Alarms,
    new_noises: &mut Vec<Noise>,
    drips: &mut crate::effects::BloodDrips,
    hp: &mut PawnHealth,
    new_hits: &mut Vec<crate::damage::PawnHit>,
) {
    let (ins, dt) = (cx.ins, cx.dt);
    react_disturbances(npc, cx, ins.disturbances);
    hear_noises(
        npc,
        &HearCx {
            senses: cx.senses,
            lvl: cx.lvl,
            blockers: cx.blockers,
            heard: ins.heard,
            lf: cx.lf,
            my_eye: cx.my_eye,
            now: cx.now,
            player_center: cx.player_center,
            stunned_now: cx.stunned_now,
        },
    );
    react_stimuli(npc, cx, ins.stim, dt);
    let looking = react_alarms(npc, cx, alarms, dt);
    check_beam(npc, cx, dt);
    check_carcass(npc, cx, looking, alarms, new_noises, dt);
    react_projectiles(npc, cx, ins.danger);
    animal_tick(npc, cx, cx.player.body.velocity, dt);
    bleed_tick(npc, &cx.me, drips, dt);
    burn_tick(npc, cx.lvl, &cx.me, hp, new_hits, dt);
}

/// HandleEnemy's Smarter AI side: a guard that sees a light go out or a door move goes to look.
pub(super) fn react_disturbances(npc: &mut Npc, cx: &ReactCx, disturbances: &[(DVec3, crate::smartai::Disturb)]) {
    let (my_eye, now) = (cx.my_eye, cx.now);
    // HandleEnemy: HandlingEnemy -> Attacking, which runs instead for a pawn with nothing to fight with.
    if !cx.stunned_now
        && !disturbances.is_empty()
        && matches!(npc.state, NpcState::Idle | NpcState::Seeking)
        && npc.weapon.is_some()
        && npc.hates("Player")
    {
        for (at, kind) in disturbances {
            if (*at - my_eye).length() <= crate::smartai::disturb_range(*kind) && cx.senses.sees(*at, 40.0, true, None).is_some() {
                if npc.state == NpcState::Idle {
                    npc.set_seek_location(*at, SeekKind::Sound, false);
                    npc.enter_seeking();
                } else if now - npc.last_seen > 2.0 {
                    npc.reseek(*at, SeekKind::Sound);
                }
                break;
            }
        }
    }
}

/// HandleWeapon / HandleHacking / HandleFutz: the continuous sights of the player's doings.
/// uc: ScriptedPawn.HandleWeapon, ScriptedPawn.HandleHacking, ScriptedPawn.HandleFutz, ScriptedPawn.WeaponDrawnScore
pub(super) fn react_stimuli(npc: &mut Npc, cx: &ReactCx, stim: &crate::reactions::Stimuli, dt: f32) {
    let (lf, now, player_center) = (cx.lf, cx.now, cx.player_center);
    let sees = |center: DVec3, height: f64, check_dir: bool, other: Option<usize>| cx.senses.sees(center, height, check_dir, other);
    let valid_enemy = |npc: &Npc, t: Target| cx.senses.valid_enemy(npc, t);
    // Continuous sights, checked every 0.25 s like a pulsing AIStartEvent: the player with a weapon out
    // (HandleWeapon), the player picking a lock or bypassing a device (HandleHacking), and one-off futzing
    // with owned things (HandleFutz).
    npc.stim_check -= dt;
    if npc.stim_check <= 0.0 && !cx.stunned_now && !cx.player_dead {
        npc.stim_check = 0.25;
        let seen_player = || sees(player_center, cx.player.params.height, true, None).is_some();
        if stim.weapon_drawn
            && lf.weapon
            && (npc.hate_weapon || npc.fear_weapon)
            && !valid_enemy(npc, Target::Player)
            && seen_player()
        {
            if npc.hate_weapon {
                npc.alliances.provoke("Player", None);
            }
            if npc.fear_weapon {
                npc.fear.increase(1.0, 0.0);
            }
            // Presence checking takes it from here if that made the player an enemy.
            if !valid_enemy(npc, Target::Player) {
                if npc.fear_weapon && npc.fear.fearful() {
                    npc.flee_from(Target::Player, player_center, now, true);
                } else {
                    npc.react_to_futz();
                }
            }
        }
        if let Some(at) = stim.hacking {
            if lf.hacking && (npc.hate_hacking || npc.fear_hacking) && sees(at, 24.0, true, None).is_some() {
                if npc.hate_hacking {
                    npc.alliances.provoke("Player", Some(1.0));
                }
                if npc.fear_hacking {
                    npc.fear.increase(0.51, 0.0);
                }
                if valid_enemy(npc, Target::Player) {
                    npc.handle_enemy(Target::Player, player_center, now, now);
                } else if npc.fear_hacking && npc.fear.fearful() {
                    npc.flee_from(Target::Player, player_center, now, true);
                } else {
                    npc.react_to_futz();
                }
            }
        }
    }
    if lf.futz && npc.react_futz && !cx.stunned_now {
        for at in &stim.futz {
            if sees(*at, 16.0, true, None).is_some() {
                npc.react_to_futz();
            }
        }
    }
}

/// The alarm and potential-enemy timers, then HandleAlarm. Returns whether the pawn is `looking` (idle or seeking
/// and not stunned, as it was before the alarm), which the carcass check uses too.
/// uc: ScriptedPawn.HandleAlarm
pub(super) fn react_alarms(npc: &mut Npc, cx: &ReactCx, alarms: &crate::alarms::Alarms, dt: f32) -> bool {
    let (my_eye, now) = (cx.my_eye, cx.now);
    let valid_enemy = |npc: &Npc, t: Target| cx.senses.valid_enemy(npc, t);
    npc.alarm_timer = (npc.alarm_timer - dt).max(0.0);
    if let Some((_, t)) = npc.potential_enemy.as_mut() {
        *t -= dt;
    }
    if npc.potential_enemy.as_ref().is_some_and(|(_, t)| *t <= 0.0) {
        npc.potential_enemy = None;
    }
    let looking = matches!(npc.state, NpcState::Idle | NpcState::Seeking) && !cx.stunned_now;
    // HandleAlarm: an alarm going off within earshot sends pawns who hate whoever set it off to search there.
    // The klaxon (AIStartEvent('Alarm', EAITYPE_Audio, 128/255, 25 x 65)) carries its full volume out to the
    // radius: the lobby guards hear the statue's front camera and run out to where it saw the player.
    // (AlarmTimer = 120 only keeps a pawn from pushing another alarm button; HandleAlarm itself always answers, and
    // needs no weapon. Seeking doesn't look for alarms, so a search runs its course first.)
    if looking && cx.lf.alarm && (npc.react_alarm || npc.fear_alarm || crate::smartai::on()) {
        for u in alarms.units.iter().filter(|u| u.active) {
            let d = u.pos.distance(my_eye);
            let r = u.hear_radius();
            if d >= r || (128.0 / 255.0) < npc.hear_threshold {
                continue;
            }
            // An overhaul's own answer to an alarm.
            if npc.state == NpcState::Idle && !npc.fear_alarm && crate::scripts::wits::on() {
                let t = u.instigator.unwrap_or(Target::Player);
                let mut f = fighter(npc, &cx.lvl.actors[npc.actor].class, cx.me.center);
                (f.state, f.player) = ("Standing", t == Target::Player);
                let numbers = [npc.surprise, npc.vis_threshold, npc.base_accuracy];
                if let Some((goes, new)) = crate::scripts::wits::alarm(&f, u.seek, numbers) {
                    [npc.surprise, npc.vis_threshold, npc.base_accuracy] = new;
                    if let Some(guess) = goes {
                        npc.alarm_timer = 120.0;
                        npc.set_seek_location(u.seek, if guess { SeekKind::Guess } else { SeekKind::Sound }, guess);
                        npc.enter_seeking();
                        break;
                    }
                    continue;
                }
            }
            // Smarter AI: his own side's alarm (never the enemy's) puts a soldier on edge and sends him there.
            if npc.alarm_timer <= 0.0 && crate::smartai::answers_alarm(npc, &u.alliance) {
                npc.alarm_timer = 120.0;
                crate::smartai::put_on_edge(npc, 90.0);
                if npc.state == NpcState::Idle {
                    npc.set_seek_location(u.seek, SeekKind::Sound, false);
                    npc.enter_seeking();
                } else {
                    npc.reseek(u.seek, SeekKind::Sound);
                }
                break;
            }
            // HandleAlarm, bFearAlarm: IncreaseFear(instigator, 2.0) -> flee.
            if npc.fear_alarm {
                npc.fear.increase(2.0, 0.0);
                if npc.fear.fearful() {
                    let t = u.instigator.unwrap_or(Target::Player);
                    npc.flee_from(t, u.seek, now, true);
                    break;
                }
            }
            if let Some(t) = u.instigator {
                if valid_enemy(npc, t) {
                    npc.alarm_timer = 120.0;
                    if npc.state == NpcState::Idle {
                        npc.set_seek_location(u.seek, SeekKind::Sound, false);
                        npc.enter_seeking();
                    } else {
                        npc.reseek(u.seek, SeekKind::Sound);
                    }
                    break;
                }
            }
        }
    }
    looking
}

/// A guard that would like to find the player notices his flashlight. Once a second, while it reacts to presence,
/// looks for enemies and has been on screen in the last 5 s, and the player is someone it may fight: if either of
/// the flashlight's lights (the beam where the view lands, the glow at his shoulders) is within 1200 and the guard is
/// inside that light's reach, or faces it with a clear line from its eyes, it reacts as to seeing the player himself
/// (goes looking where the player is, not where the light is).
/// uc: ScriptedPawn.CheckBeamPresence
pub(super) fn check_beam(npc: &mut Npc, cx: &ReactCx, dt: f32) {
    npc.beam_check -= dt;
    if !npc.react_presence
        || !cx.lf.enemy
        || npc.beam_check > 0.0
        || cx.now - npc.last_rendered >= 5.0
        || !matches!(npc.state, NpcState::Idle | NpcState::Seeking)
    {
        return;
    }
    npc.beam_check = 1.0;
    if cx.player_dead || !cx.senses.valid_enemy(npc, Target::Player) {
        return;
    }
    let me = cx.me.center;
    let lit = crate::dynlight::beams().into_iter().any(|(at, reach)| {
        let d = (at - me).length();
        d <= 1200.0 && (d < reach || cx.senses.sees(at, 0.0, true, None).is_some())
    });
    if !lit {
        return;
    }
    if env_on!("DXVIEW_BEAMLOG") {
        println!("BEAM {} notices the flashlight", cx.lvl.actors[npc.actor].name);
    }
    // HandleSighting(player)
    if npc.state == NpcState::Idle {
        npc.set_seek_location(cx.player_center, SeekKind::Sight, false);
        npc.enter_seeking();
    } else {
        npc.reseek(cx.player_center, SeekKind::Sight);
    }
}

/// CheckCarcassPresence (and the Bodies Raise Alarms enhancement).
/// uc: ScriptedPawn.CheckCarcassPresence, ScriptedPawn.GetCarcassData, ScriptedPawn.AddCarcass
// native: ScriptedPawn.HaveSeenCarcass
pub(super) fn check_carcass(
    npc: &mut Npc,
    cx: &ReactCx,
    looking: bool,
    alarms: &mut crate::alarms::Alarms,
    new_noises: &mut Vec<Noise>,
    dt: f32,
) {
    let (lvl, pawns, blockers, me) = (cx.lvl, cx.pawns, cx.blockers, cx.me);
    let sees = |center: DVec3, height: f64, check_dir: bool, other: Option<usize>| cx.senses.sees(center, height, check_dir, other);
    // CheckCarcassPresence: a body within 1200 that this pawn cares about (a friend killed by someone it hates,
    // or any friend for bHateCarcass) and can see: search there; bHateCarcass also makes the killers' alliance
    // an enemy on sight for 15 s. Unconscious bodies don't count (bEmitCarcass).
    npc.carcass_check -= dt;
    // The Nameless Mod: a pawn that hates break-ins (TNMPawn.bHateBreakAndEnter, set by its AllianceToggleTrigger)
    // takes the player standing where he shouldn't as if he were carrying a body killed by the player.
    if looking
        && cx.lf.carcass
        && npc.carcass_check <= 0.0
        && crate::tnmmode::active()
        && crate::tnmtriggers::break_enter_hated(actor_tag(&lvl.actors[npc.actor]))
        && sees(cx.player_center, 40.0, true, None).is_some()
    {
        npc.carcass_check = 0.5;
        if npc.hate_carcass {
            npc.potential_enemy = Some(("Player".to_string(), 15.0));
        }
        if npc.state == NpcState::Idle {
            npc.set_seek_location(cx.player_center, SeekKind::Carcass, false);
            npc.enter_seeking();
        }
    }
    if looking
        && cx.lf.carcass
        && (npc.hate_carcass || npc.react_carcass || npc.fear_carcass)
        && npc.carcasses_seen.len() < 4
        && npc.carcass_check <= 0.0
    {
        npc.carcass_check = 0.1;
        let body_alarms = body_alarms();
        let found = pawns.iter().find(|p| {
            p.dead
                && (p.emit_carcass || body_alarms && p.any_body)
                && p.on_ground
                && p.blocker != npc.blocker
                && !npc.carcasses_seen.contains(&p.blocker)
                && p.pos.distance(me.center) < 1200.0
                && (npc.fear_carcass
                    || (npc.alliances.friendly_to(&p.alliance)
                        && (npc.hate_carcass
                            || (npc.react_carcass && npc.hates(&p.killer_alliance)))))
                && sees(p.pos, 8.0, true, None).is_some()
        });
        if let Some(p) = found {
            npc.carcasses_seen.push(p.blocker);
            if npc.hate_carcass && !p.killer_alliance.is_empty() {
                npc.potential_enemy = Some((p.killer_alliance.clone(), 15.0));
            }
            // The killer: the player, or the nearest pawn of the killer's alliance.
            let killer = if p.killer_alliance.eq_ignore_ascii_case("Player") || p.killer_alliance.is_empty() {
                Some(Target::Player)
            } else {
                pawns
                    .iter()
                    .filter(|k| !k.dead && k.alliance.eq_ignore_ascii_case(&p.killer_alliance))
                    .min_by(|a, b| a.pos.distance(me.center).total_cmp(&b.pos.distance(me.center)))
                    .map(|k| Target::Pawn(k.blocker))
            };
            if npc.fear_carcass {
                npc.fear.increase(2.0, 0.0);
            }
            let flee = npc.fear_carcass && npc.fear.fearful() && !killer.is_some_and(|k| cx.senses.valid_enemy(npc, k));
            if flee {
                // SetEnemy(killer, , true); GotoState('Fleeing').
                npc.flee_from(killer.unwrap_or(Target::Player), p.pos, cx.now, true);
            } else if npc.state == NpcState::Idle {
                npc.set_seek_location(p.pos, SeekKind::Carcass, false);
                npc.enter_seeking();
            } else {
                npc.reseek(p.pos, SeekKind::Carcass);
            }
            // Enhancement (Bodies Raise Alarms): an armed pawn who finds a friend's body runs for the nearest
            // alarm (then searches the body), or else shouts so others nearby come and look.
            if body_alarms && npc.weapon.is_some() && npc.alarm_timer <= 0.0 && npc.alliances.friendly_to(&p.alliance) {
                let me_b = npc.blocker;
                let al = npc.alliances.clone();
                if let Some(i) = alarms.find_target(me_b, me.center, |a| al.hostile_to(a) || a == "Player") {
                    alarms.units[i].associated = Some(me_b);
                    npc.alert = Some((i, 0.0));
                    npc.state = NpcState::Alerting;
                    npc.route = None;
                    npc.body_alarm = Some(p.pos);
                    println!("PAWN {} runs for the alarm (a body)", lvl.actors[npc.actor].name);
                } else {
                    npc.alarm_timer = 30.0;
                    let me = Some(Target::Pawn(npc.blocker));
                    new_noises.push(Noise { pos: me_center_of(blockers, npc.blocker), volume: 1.0, radius: 1200.0, maker: me, instigator: None, kind: NoiseKind::Alert });
                }
            }
            println!(
                "PAWN {} found a body (killed by {})",
                lvl.actors[npc.actor].name, p.killer_alliance
            );
        }
    }
}

/// ReactToProjectiles: a live grenade in view. If whoever threw it is an enemy, fight them; otherwise
/// (bAvoidHarm) get away from it (AvoidingProjectiles).
/// uc: ScriptedPawn.ReactToProjectiles, ScriptedPawn.HandleProjectiles, ScriptedPawn.IsProjectileDangerous, ScriptedPawn.GetProjectileList
pub(super) fn react_projectiles(npc: &mut Npc, cx: &ReactCx, danger: &[(DVec3, f64, Option<usize>)]) {
    let (blockers, me, now, player_center) = (cx.blockers, cx.me, cx.now, cx.player_center);
    // Already getting clear: every half second look at the dangers again (AvoidingProjectiles' loop). Danger at
    // the spot it stands on -> pick a new way out; safe here but a projectile still live -> stand and watch it;
    // nothing left -> back to its orders.
    // uc: ScriptedPawn.AvoidingProjectiles.PickDestination
    // uc: ScriptedPawn.AvoidingProjectiles:Begin
    // uc: ScriptedPawn.AvoidingProjectiles:Watch
    // uc: ScriptedPawn.AvoidingProjectiles:Done
    // uc: ScriptedPawn.IsLocationDangerous
    // uc: ScriptedPawn.AddProjectileToList
    if npc.avoiding > 0.0 {
        npc.avoid_check -= cx.dt;
        if npc.avoid_check > 0.0 {
            return;
        }
        npc.avoid_check = 0.5;
        let dangerous = |at: DVec3| danger.iter().any(|(pos, blast, _)| pos.distance(at) < blast.max(160.0) * 1.5);
        let live = danger.iter().filter(|(pos, blast, _)| pos.distance(me.center) < blast.max(160.0) * 3.0).min_by(|a, b| {
            a.0.distance(me.center).total_cmp(&b.0.distance(me.center))
        });
        let Some((nearest, _, _)) = live else {
            npc.avoiding = 0.0;
            npc.avoid_watch = None;
            return;
        };
        npc.avoiding = 10.0;
        let arrived = npc.flee_dest.is_none_or(|d| (d - me.center).truncate().length() <= 24.0);
        if dangerous(me.center) {
            if arrived {
                npc.flee_dest = Some(me.center + away_vector(npc, cx, danger));
                npc.route = None;
            }
            npc.avoid_watch = None;
        } else if arrived {
            npc.flee_dest = None;
            npc.route = None;
            npc.avoid_watch = Some(*nearest);
        }
        return;
    }
    if (npc.react_projectiles || npc.avoid_harm)
        && !cx.stunned_now
        && !matches!(npc.state, NpcState::Dead | NpcState::Burning)
    {
        for (pos, blast, from) in danger {
            let near = pos.distance(me.center) < blast.max(160.0) * 1.5;
            if !near || cx.senses.sees(*pos, 4.0, true, None).is_none() {
                continue;
            }
            let who = match from {
                None => Target::Player,
                Some(b) => Target::Pawn(*b),
            };
            if npc.react_projectiles
                && cx.senses.valid_enemy(npc, who)
                && matches!(npc.state, NpcState::Idle | NpcState::Seeking)
                && npc.weapon.is_some()
            {
                npc.begin_attack(who, target_pos(who, player_center, &blockers.list), now);
            }
            if npc.avoid_harm && npc.avoiding <= 0.0 {
                npc.avoiding = 10.0;
                npc.avoid_check = 0.5;
                npc.flee_dest = Some(me.center + away_vector(npc, cx, danger));
                npc.route = None;
            }
            break;
        }
    }
}

/// Where to run from the dangers in range (ComputeAwayVector): the sum of the directions away from each one, leaning
/// toward the way the pawn is already running; then the reachable path point whose direction is nearest that way
/// (ReachablePathnodes), else a short run (half the pawn's ground speed) that way give or take 20 degrees. With
/// nothing in range, a short run anywhere. Returns the offset from the pawn.
/// uc: ScriptedPawn.ComputeAwayVector
pub(super) fn away_vector(npc: &Npc, cx: &ReactCx, danger: &[(DVec3, f64, Option<usize>)]) -> DVec3 {
    let me = cx.me.center;
    let segment = npc.params.ground_speed * 0.5;
    let flat = |v: DVec3| DVec3::new(v.x, v.y, 0.0);
    let mut away = DVec3::ZERO;
    for (pos, blast, _) in danger {
        let d = pos.distance(me);
        if d >= blast.max(160.0) * 1.5 {
            continue;
        }
        let dir = if d > 0.0 { (*pos - me) / d } else { random_dir() };
        away -= dir;
    }
    if away == DVec3::ZERO {
        return random_dir() * segment;
    }
    if let Some(b) = npc.body.as_ref() {
        away += flat(b.velocity).normalize_or_zero() * 0.9;
    }
    let want = away.y.atan2(away.x);
    let lvl = cx.lvl;
    let best = lvl
        .nav
        .reachable_pathnodes(me.to_array(), npc.params.radius, npc.params.height, 32, false, |i| {
            clear_line(lvl, me, DVec3::from_array(lvl.nav.points[i].pos), npc.params.radius)
        })
        .into_iter()
        .map(|(i, _)| {
            let to = DVec3::from_array(lvl.nav.points[i].pos) - me;
            let off = (to.y.atan2(to.x) - want + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI;
            (off.abs(), to)
        })
        .min_by(|a, b| a.0.total_cmp(&b.0));
    match best {
        Some((_, to)) => to,
        None => {
            let jitter = |r: f32| (r as f64 - 0.5) * 40f64.to_radians();
            let yaw = want + jitter(crate::sound::frand());
            let pitch = jitter(crate::sound::frand());
            DVec3::new(yaw.cos() * pitch.cos(), yaw.sin() * pitch.cos(), pitch.sin()) * segment
        }
    }
}

/// Animal.Wandering.Tick / FrightenedByPawn: every 0.5 s, look for a big pawn within 500 heading this way
/// (ShouldBeStartled) and keep out of its path (AvoidingPawn: ~100 units away from where it's going).
/// uc: Animal.FrightenedByPawn, Animal.ShouldBeStartled, Rat.ShouldBeStartled, CleanerBot.ShouldBeStartled, CleanerBot.FrightenedByPawn, Animal.FleeFromPawn, ScriptedPawn.AvoidingPawn.PickDestination, ScriptedPawn.AvoidingPawn:Avoid
pub(super) fn startle_check(npc: &mut Npc, lvl: &dx_level::Level, me: &Cylinder, pawns: &[Snap], player: Option<(DVec3, DVec3)>, dt: f32) {
    npc.startle_timer += dt;
    if npc.startle_timer <= 0.5 {
        return;
    }
    npc.startle_timer = 0.0;
    let rat = crate::tnmpawn::kind(&lvl.actors[npc.actor].class) == "Rat";
    let (t_max, k) = if rat {
        (3.0, 1.5)
    } else if npc.cleaner {
        (2.0, 0.8)
    } else {
        (2.0, 0.6)
    };
    let startled = |pos: DVec3, vel: DVec3| -> bool {
        let speed = vel.length();
        if speed < 20.0 {
            return false;
        }
        let t = pos.distance(me.center) / speed;
        t <= t_max && me.center.distance(pos + vel * t) < speed * k
    };
    // Only pawns too tall to step over it count (MaxStepHeight vs 1.5 x its height).
    let mut fear: Option<(DVec3, DVec3)> = None;
    if let Some((pos, vel)) = player.filter(|(p, v)| startled(*p, *v)) {
        fear = Some((pos, vel));
    }
    if fear.is_none() {
        for p in pawns {
            if p.blocker == npc.blocker
                || p.dead
                || p.alliance == npc.alliance
                || p.height * 0.5 <= me.height
            {
                continue;
            }
            if p.pos.distance(me.center) < 500.0 && startled(p.pos, p.vel) {
                fear = Some((p.pos, p.vel));
                break;
            }
        }
    }
    if let Some((pos, vel)) = fear {
        let speed = vel.length();
        let t = if speed > 0.0 {
            pos.distance(me.center) / speed
        } else {
            1.0
        };
        let ahead = pos + vel * (t * 0.98);
        // AvoidingPawn.PickDestination: ~100 units (x 0.9 - 1.1) away from where it will be, else away
        // from where it is, else along its path, else against it (AIDirectionReachable, 20 at least);
        // else stay put.
        let mag = 100.0 * (crate::sound::frand() as f64 * 0.2 + 0.9);
        let along = if speed > 0.0 { vel } else { DVec3::ZERO };
        let dest = [me.center - ahead, me.center - pos, along, -along]
            .into_iter()
            .find_map(|d| direction_reachable_v(lvl, me.center, &npc.params, d, 20.0, mag));
        npc.flee_dest = Some(dest.unwrap_or(me.center));
        npc.avoiding = 0.6;
        npc.route = None;
    }
}
