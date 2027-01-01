//! ScriptedPawn AI: standing orders (Standing, Patrolling, Wandering, Sitting), pathfinding over the level's
//! NavigationPoints, and combat.
//!
//! Each pawn knows its alliance and how it feels about other alliances (`InitialAlliances`), sees with a
//! 160 degree field of view out to `SightRadius` with a line-of-sight trace, reacts after a short surprise
//! delay, turns at its `RotationRate`, closes in (along the path network when there is no direct line)
//! when the target is out of accurate range, and fires its `InitialInventory` weapon with Deus Ex's spread
//! (weapon BaseAccuracy + pawn BaseAccuracy). Pawns that are shot become hostile to whoever shot them
//! (`bHateShot`). When the enemy is lost they go back to their orders. Weapons are holstered outside
//! combat unless `bKeepWeaponDrawn`; two-handed weapons (Mass >= 30) use the *2H animation set.

use crate::actors::{Animated, Blockers, Deco, World};
use crate::movers::{HudMessage, Movers};
use crate::stealth::{Noise, NoiseKind, Noises};
use crate::weapons::{
    spawn_mesh_parts, spread_dir, weapon_stats, Clip, LastAttacker, PawnHealth, RuntimeAssets,
    WeaponStats,
};
use crate::{FlyCam, LevelRes, Player, SkyCam};
use bevy::prelude::*;
use dx_level::actors::rotator_to_bevy_mat3;
use dx_level::collision::{trace_cylinder, Cylinder};
use dx_level::ue_to_bevy;
use glam::DVec3;
use imsim_core::movement::{Character, CollisionWorld, MoveParams, Physics};
use unreal_pkg::props::{find, Property, Value};

mod player_health;
mod afflictions;
mod npc;
mod requests;
mod steering;
mod routes;
mod orders;
mod seek;
mod alarmed;
mod puppets;
mod react;
mod upkeep;
mod animate;
mod senses;
mod attack;
mod doors;
mod fire;
mod hits;
mod held;
mod feeding;
mod creatures;

pub use player_health::*;
pub use afflictions::*;
pub use npc::*;
pub use requests::*;
pub use steering::*;
use routes::*;
pub use orders::*;
use seek::*;
pub use alarmed::*;
use puppets::*;
use react::*;
use upkeep::*;
use animate::*;
use senses::*;
use attack::*;
use doors::*;
use fire::*;
use hits::*;
pub use held::*;
pub use feeding::*;
pub use creatures::*;

/// Deus Ex "Medium" combat difficulty: damage NPCs deal to the player is multiplied by this.
/// DeusExPlayer.CombatDifficulty (chosen at New Game; see travel.rs).

/// Player body parts (DeusExPlayer HealthHead, HealthTorso, HealthArmLeft/Right, HealthLegLeft/Right).
pub const P_HEAD: usize = 0;
pub const P_TORSO: usize = 1;
pub const P_ARM_L: usize = 2;
pub const P_ARM_R: usize = 3;
pub const P_LEG_L: usize = 4;
pub const P_LEG_R: usize = 5;

/// The game's flags (FlagBase).
#[derive(Resource, Default)]
pub struct GameFlags(pub imsim_core::flags::FlagBase);

/// Every takedown so far: lethal (killed) or non-lethal (knocked out: riot prod, tranquilliser darts, baton, gas
/// and so on), and whether the player did it. For the reactions and story beats that care how JC works.
#[derive(Resource, Default)]
pub struct Takedowns {
    pub log: Vec<Takedown>,
}

#[derive(Debug, Clone)]
pub struct Takedown {
    pub name: String,
    /// The pawn's alliance (NSF, UNATCO...).
    pub alliance: String,
    pub class: String,
    pub lethal: bool,
    pub by_player: bool,
    pub damage_type: &'static str,
}

impl Takedowns {
}

/// One pawn as the others see it this frame (npc_system's snapshot for target selection and distress calls).
/// SwitchToBestWeapon's view of the enemy: distance, collision radius, Robot / DeusExPlayer, bStunned, bOnFire and
/// its weapon's (min, accurate) range.
#[derive(Clone, Copy, Default)]
struct EnemyInfo {
    range: f64,
    radius: f64,
    robot: bool,
    player: bool,
    stunned: bool,
    on_fire: bool,
    wrange: Option<(f32, f32)>,
}

#[derive(Default)]
struct Snap {
    blocker: usize,
    alliance: String,
    dead: bool,
    target: Option<Target>,
    last_seen: f32,
    enemy_timeout: f32,
    alliances: imsim_core::alliance::AllianceTable,
    pos: DVec3,
    emit_carcass: bool,
    /// Any body (dead or unconscious, not a robot) - for the Bodies Raise Alarms enhancement.
    any_body: bool,
    /// A body an animal could eat: dead or unconscious, not carried, not a robot (animals too).
    meat: bool,
    killer_alliance: String,
    on_ground: bool,
    vel: DVec3,
    height: f64,
    bind: String,
    /// An EMP'd robot (state Disabled).
    disabled: bool,
    /// Multiplayer: a player's body (that player's id).
    net_player: Option<u8>,
    yaw: f64,
    /// bStunned (Stunned / RubbingEyes) and burning, and the held weapon's (min, accurate) range
    /// (SwitchToBestWeapon reads them off the enemy).
    stunned: bool,
    on_fire: bool,
    wrange: Option<(f32, f32)>,
    /// What it's doing, for another pawn weighing it as a threat (FindBestEnemy): 0 calm and unarmed, fleeing or
    /// burning; 1 armed; 2 attacking (whom: `target`); 3 sounding an alarm.
    combat: u8,
    robot: bool,
    /// In a conversation: ignored by other pawns until it ends (MakePawnIgnored).
    talking: bool,
}

/// npc_system's working buffers, kept between frames so a frame allocates nothing once they're warm.
#[derive(Default)]
pub struct NpcScratch {
    snaps: Vec<Snap>,
    solid: Vec<Cylinder>,
    heard: Vec<Noise>,
}

/// uc: ScriptedPawn.Tick
#[allow(clippy::too_many_arguments)]
pub fn npc_system(
    time: Res<Time>,
    level: Res<LevelRes>,
    mut blockers: ResMut<Blockers>,
    mv: Res<Movers>,
    player: Res<Player>,
    mut ph: ResMut<PlayerHealth>,
    mut hp: ResMut<PawnHealth>,
    mut attackers: ResMut<LastAttacker>,
    _hud: Res<HudMessage>,
    mut assets: ResMut<RuntimeAssets>,
    cam: Single<&Transform, (With<FlyCam>, Without<SkyCam>, Without<Npc>)>,
    mut q: Query<(&mut Npc, &mut Deco, &mut Animated, &mut Transform, &mut Afflictions), Without<OutOfWorld>>,
    walk_test: Option<Res<crate::WalkTest>>,
    mut test_clock: Local<f32>,
    (
        mut deco_hits,
        mut pawn_hits,
        mut noises,
        plight,
        carrying,
        mut launches,
        mut blood,
        mut drips,
    ): (
        ResMut<crate::destruct::DecoHits>,
        ResMut<crate::damage::PawnHits>,
        ResMut<Noises>,
        Res<crate::stealth::PlayerLight>,
        Res<crate::carry::Carrying>,
        ResMut<crate::projectiles::Launches>,
        ResMut<crate::effects::BloodFx>,
        ResMut<crate::effects::BloodDrips>,
    ),
    (mut booms, mut gibs, mut weapon_drops, mut alarms, mut flags, mut takedowns, mut scratch): (
        ResMut<crate::explosion::Explosions>,
        ResMut<crate::effects::Gibs>,
        ResMut<WeaponDrops>,
        ResMut<crate::alarms::Alarms>,
        ResMut<GameFlags>,
        ResMut<Takedowns>,
        Local<NpcScratch>,
    ),
) {
    // The Nameless Mod's PlayersOnly cheat (Level.bPlayersOnly): every pawn stands still.
    if crate::tnmcheats::players_only() {
        return;
    }
    let _prof = crate::prof::scope("ai::npc_system");
    let NpcScratch { snaps, solid: solid_buf, heard: heard_buf } = &mut *scratch;
    let danger: Vec<(DVec3, f64, Option<usize>)> = crate::grenades::DANGER
        .lock()
        .map(|d| d.clone())
        .unwrap_or_default();
    // Everything heard since last frame (footsteps, shots, landings, cries); pawns add their own for next frame.
    let heard = gather_heard(heard_buf, &mut noises.0);
    let disturbances = crate::smartai::take_disturbances();
    let stim = crate::reactions::take();
    let mut new_noises: Vec<Noise> = Vec::new();
    // A mod's people may have a say in what hurts them (scripts.rs).
    crate::scripts::screen_hits(&mut pawn_hits.0, &blockers);
    let mut hits_by = hits_by_pawn(&mut pawn_hits.0);
    let mut new_hits: Vec<crate::damage::PawnHit> = Vec::new();
    let (dt, now) = npc_clock(walk_test.is_some(), &time, &mut test_clock);
    let lvl = &level.0;
    let (_player_eye, player_center, player_yaw, player_cyl) = player_view(&cam, &player);
    let pose = env_val!("DXVIEW_POSE").map(str::to_owned);

    fill_snaps(snaps, q.iter().map(|(n, d, ..)| (n, d)));
    let pawns: &[Snap] = snaps;
    // A Modern deathmatch's living level (living.rs): heat from what the level's staff hear, suffer and see.
    if crate::living::host_active() {
        let staff: Vec<crate::living::StaffEye> = q
            .iter()
            .filter(|(n, ..)| n.net.is_none() && n.net_player.is_none() && !n.animal && n.state != NpcState::Dead)
            .filter_map(|(n, ..)| {
                let c = blockers.list.get(n.blocker)?;
                (c.radius > 0.0).then(|| crate::living::StaffEye { blocker: n.blocker, eye: eye_of(c), yaw: n.yaw, sight: n.sight_radius })
            })
            .collect();
        let mut players: Vec<(u8, DVec3, DVec3)> = pawns.iter().filter(|p| !p.dead).filter_map(|p| p.net_player.map(|id| (id, p.pos, p.vel))).collect();
        if !ph.dead {
            players.push((crate::deathmatch::my_id(), player_center, player.body.velocity));
        }
        // The staff's bodies lying about (framing.rs looks for them; uniforms.rs strips them).
        let me_id = crate::deathmatch::my_id();
        let bodies: Vec<crate::living::StaffBody> = q
            .iter()
            .filter(|(n, ..)| n.net.is_none() && n.net_player.is_none() && !n.animal && n.state == NpcState::Dead && !n.hp_body.robot)
            .map(|(n, d, ..)| crate::living::StaffBody {
                blocker: n.blocker,
                pos: d.body.location,
                killer: if n.killer_bind.eq_ignore_ascii_case("JCDenton") {
                    Some(me_id)
                } else {
                    n.killer_bind.strip_prefix("NetPlayer").and_then(|x| x.parse::<u8>().ok())
                },
                hidden: n.carried || crate::scriptworld::is_hidden(n.actor),
            })
            .collect();
        crate::living::observe(lvl, dt, &heard, &hits_by, &staff, &players, &bodies);
    }

    let ai_log = walk_test.is_some() || env_on!("DXVIEW_AILOG");
    // Orders wait while their pawn is in a conversation (ConvOrders, applied when it ends).
    let pawn_orders = crate::triggers::take_orders();
    let busy_tags = defer_busy_orders(&pawn_orders, lvl, q.iter().map(|(n, ..)| n));
    let react_in = ReactIn { heard: &heard, disturbances: &disturbances, stim: &stim, danger: &danger };
    if let Ok(mut c) = CLEANERS.lock() {
        c.clear();
    }
    solid_buf.clear();
    // The player's own burn timer, once a frame (it used to tick once per live pawn: burning ended sooner and hurt
    // faster the more pawns there were).
    player_burn_tick(&mut ph, dt);
    let movers_moving = mv.rt.iter().any(|r| r.interpolating);
    for (mut npc, mut deco, mut an, mut tf, mut aff) in &mut q {
        let npc = &mut *npc;
        let aff = &mut *aff;
        let _a1 = crate::prof::scope("ai/1 setup+damage");
        npc.just_fired = false;
        npc.weapon_timer += dt;
        // Multiplayer: a puppet (a pawn the host runs, or a player's body) only goes where the network says; hits
        // on it are sent to whoever they count for.
        if npc.net.is_some() {
            if let Some(list) = hits_by.remove(&npc.blocker) {
                crate::netplay::puppet_hits(npc.actor, npc.net_player, &list);
            }
            lazy_init(npc, &mut deco, lvl, &mut assets, &mut blockers);
            puppet_step(npc, &mut deco, &mut an, &mut tf, &mut blockers, &level, &mut assets, (&mut gibs, &mut booms), dt);
            continue;
        }
        let state_before = std::mem::discriminant(&npc.state);
        if npc.state == NpcState::Dead {
            // Bitten by an animal: bites build up on the body, and at 0.8 x its mass it comes apart.
            // uc: DeusExCarcass.TakeDamage (deviation: only bites count for now; shots at bodies don't)
            // Bodies take no shove (the death fall / ragdoll carries the blast).
            crate::damage::take_push(npc.blocker);
            let bitten = take_bites(npc.blocker);
            if bitten > 0.0 && !npc.carried {
                npc.body_damage += bitten;
                if npc.body_damage >= 0.8 * fv(&lvl.actors[npc.actor].props, "Mass", 150.0) {
                    gibs.0.push((deco.body.location, npc.params.radius, npc.params.height, false));
                    npc.carried = true;
                    npc.searched = true;
                    blockers.list[npc.blocker].radius = 0.0;
                    blockers.list[npc.blocker].height = 0.0;
                    continue;
                }
            }
            if let Some((vel, left)) = npc.death_slide {
                let step = dt.min(left);
                let from = deco.body.location;
                let to = from + vel * step as f64;
                let hit = lvl.collision.trace(from, to, DVec3::new(4.0, 4.0, 4.0));
                let at = from + (to - from) * hit.fraction;
                npc.death_slide = (!hit.blocked() && left > dt).then_some((vel, left - dt));
                place_pawn(npc, &mut deco, &mut tf, &mut blockers, at);
                if npc.death_slide.is_none() && env_val!("DXVIEW_PAWNLOG").is_some_and(|n| lvl.actors[npc.actor].name.eq_ignore_ascii_case(n)) {
                    println!("PAWNLOG {} slid with the fall to ({:.0},{:.0},{:.0})", lvl.actors[npc.actor].name, at.x, at.y, at.z);
                }
            }
            continue;
        }
        if killswitch_step(npc, &mut an, lvl, &blockers, &mut new_hits, dt) {
            continue;
        }
        let (con_look, con_hold) = conversation_face(npc, &mut an, dt);
        // A friend who turned on the player calms down (the agitation drained): while still facing him in a fight
        // it says so (its friendly-again bark) and the attack ends as the player stops being an enemy.
        // uc: ScriptedPawn.PlayAllianceFriendlySound
        let hostile_now = npc.hates("Player");
        if npc.hostile_to_player && !hostile_now && npc.state == NpcState::Attacking && npc.target == Some(Target::Player) {
            crate::consys::bark(npc.blocker, crate::consys::BarkMode::AllianceFriendly);
        }
        npc.hostile_to_player = hostile_now;
        if !npc.in_con {
            if let Some((o, t)) = npc.conv_orders.take() {
                npc.set_orders(lvl, &o, &t, player_center, now);
            }
        }
        // OrdersTrigger / AllianceTrigger (and conversations' triggers) for pawns tagged so.
        if !pawn_orders.is_empty() {
            apply_pawn_orders(npc, lvl, &pawn_orders, &busy_tags, player_center, now);
        }
        // Lazy setup: weapon from InitialInventory, seat, walking body once the pawn has landed.
        lazy_init(npc, &mut deco, lvl, &mut assets, &mut blockers);
        if !ensure_walking_body(npc, &deco, lvl) {
            continue;
        }

        {
            let at = blockers.list[npc.blocker].center;
            let list = hits_by.entry(npc.blocker).or_default();
            stomp_step(npc, lvl, at, player.params.mass, list);
        }

        // uc: ScriptedPawn.FallingState.Landed
        // Spec (our words): landing faster than 700 units/s (not into water) hurts each leg by 0.14 and the torso by
        // 0.04 per unit/s over 700, as 'fell' damage the pawn does to itself. The original aims the leg hits at its
        // location + (-1,0,-1) and (1,0,-1) in world space, so which leg each lands on depends on the facing.
        if let Some(v) = npc.fall_speed.take() {
            let at = blockers.list[npc.blocker].center;
            let over = (v - 700.0) as f32;
            let list = hits_by.entry(npc.blocker).or_default();
            for (off, k) in [(DVec3::new(-1.0, 0.0, -1.0), 0.14), (DVec3::new(1.0, 0.0, -1.0), 0.14), (DVec3::new(0.0, 0.0, 1.0), 0.04)] {
                list.push(crate::damage::PawnHit {
                    blocker: npc.blocker,
                    damage: over * k,
                    damage_type: "fell",
                    hit_loc: at + off,
                    attacker: Some(npc.blocker),
                    attacker_pos: at,
                    world: true,
                });
            }
        }
        // Damage taken since last frame (shots, prods), and the reaction to it.
        npc.take_hit_timer = (npc.take_hit_timer - dt).max(0.0);
        if let Some(list) = hits_by.remove(&npc.blocker) {
            let mut hit_cx = HitCx {
                lvl, pawns, player_center, now,
                blockers: &mut blockers, new_noises: &mut new_noises, flags: &mut flags, takedowns: &mut takedowns,
                booms: &mut booms, weapon_drops: &mut weapon_drops, hp: &mut hp, gibs: &mut gibs, drips: &mut drips,
                attackers: &mut attackers,
            };
            if apply_hits(list, npc, &mut deco, &mut an, aff, &mut hit_cx) {
                continue;
            }
        }

        drop(_a1); let _a2 = crate::prof::scope("ai/2 render check");
        let me = blockers.list[npc.blocker];
        let my_eye = eye_of(&me);
        let (check_other, check_player) = render_check(npc, lvl, &me, &cam, _player_eye, player_center, now, dt);
        // Leaving (or done fleeing, for a pawn told to leave after it): it goes once unseen for five seconds.
        // uc: ScriptedPawn.Leaving.BeginState
        // uc: ScriptedPawn.Fleeing.EndState
        // uc: ScriptedPawn.Tick
        if npc.state == NpcState::Fleeing {
            npc.fled = true;
        } else if std::mem::take(&mut npc.fled) && npc.leave_after_fleeing {
            npc.disappear = true;
        }
        if npc.disappear && npc.state != NpcState::Dead && now - npc.last_rendered > 5.0 && now > 5.0 {
            if !npc.vanishing {
                npc.vanishing = true;
                world_req(WorldReq::Vanish(npc.blocker));
                println!("DISAPPEAR {}", npc.bind_name);
            }
        }
        let world = World { level: lvl, blockers: &blockers.list, ignore: Some(npc.blocker), pushable: None, movers: Some(&mv.rt) };
        pawn_timers(npc, &mut ph, &world, &me, player_center, dt);
        smart_tick(npc, &me, &mut new_noises, dt);
        drop(_a2); let _a3 = crate::prof::scope("ai/3 senses+think");
        let stunned_now = matches!(
            npc.state,
            NpcState::Stunned(_) | NpcState::TakingHit(_) | NpcState::RubbingEyes(_)
        );
        reaction_level_tick(npc, dt);
        let facing = DVec3::new(npc.yaw.cos(), npc.yaw.sin(), 0.0);
        let (sight_radius, fov_cos, vfov_tan, min_ang_tan) = (npc.sight_radius, npc.fov_cos, npc.vfov_tan, npc.min_ang_tan);
        // AICanSee: within SightRadius, inside the field of view (when checked), and a clear line from the eyes
        // to the head, middle or feet. Returns the distance.
        let senses = Senses {
            class: &lvl.actors[npc.actor].class,
            world: &world,
            pawns,
            my_eye,
            radius: me.radius,
            facing,
            sight_radius,
            fov_cos,
            vfov_tan,
            min_ang_tan,
            player_radius: player.params.radius,
            player_dead: ph.dead,
        };
        npc.alliances.tick(dt);
        if !npc.animal && crate::living::host_active() {
            crate::living::staff_table(&mut npc.alliances);
        }
        npc.cycle += dt;
        npc.think -= dt;
        sight_check(
            npc,
            &SightCx {
                senses: &senses, blockers: &blockers, ph: &ph, player: &player, plight: &plight,
                my_eye, now, player_center, check_other, check_player, stunned_now,
            },
        );

        drop(_a3); let _a4 = crate::prof::scope("ai/4 reactions");
        // The reaction callbacks (ScriptedPawn.UpdateReactionCallbacks): which stimuli this state listens for
        // (SetReactions), and what the pawn's bReact / bHate / bFear flags make of each.
        npc.fear.tick(dt);
        npc.futz_timer = (npc.futz_timer - dt).max(0.0);
        let lf = npc.looking_for(con_look.is_some(), !crate::consys::third_person());
        let rcx = ReactCx {
            senses: &senses, lvl, pawns, blockers: &blockers, player: &player, lf: &lf, ins: &react_in,
            me, my_eye, now, dt, player_center, stunned_now, player_dead: ph.dead,
        };
        reaction_steps(npc, &rcx, &mut alarms, &mut new_noises, &mut drips, &mut hp, &mut new_hits);
        // A third-person conversation blocks reactions (BlockReactions).
        if con_hold
            && npc.state != NpcState::Dead
            && npc.state != NpcState::Idle
            && npc.on_fire.is_none()
        {
            npc.state = NpcState::Idle;
            npc.readiness = 0.0;
            npc.target = None;
        }
        if npc.lured() && npc.state != NpcState::Dead && npc.on_fire.is_none() {
            npc.state = NpcState::Idle;
            npc.readiness = 0.0;
            npc.target = None;
        }
        drop(_a4); let _a5 = crate::prof::scope("ai/5 act");
        // Act.
        // Attacking's state code starts over at Begin (RunToRange's TurnToward) each time the pawn attacks anew.
        if npc.state != NpcState::Attacking {
            npc.atk_phase = AtkPhase::TurnFirst;
        }
        // The context the state functions take (it borrows the outputs mutably, so it lives only for this step).
        let (mut wish, mut running, mut firing) = {
            let mut act_cx = ActCx {
                lvl, senses: &senses, blockers: &blockers, world: &world, hp: &hp, player: &player,
                player_cyl: &player_cyl, carrying: &carrying, walk_test: walk_test.as_deref(),
                player_center, player_yaw, now, dt, me, my_eye,
                ph: &mut ph, alarms: &mut alarms, weapon_drops: &mut weapon_drops, deco_hits: &mut deco_hits,
                launches: &mut launches, blood: &mut blood, new_hits: &mut new_hits, new_noises: &mut new_noises,
            };
            act_state(npc, &mut an, &mut act_cx, con_look)
        };
        // The Nameless Mod: a robot AugBot took over (TNMRobot state dominated, ignores all) moves only as the
        // player drives it and faces his view.
        if npc.script_loop.is_some() && npc.state != NpcState::Dead {
            npc.target = None;
            npc.state = NpcState::Idle;
            firing = false;
            running = false;
            wish = DVec3::ZERO;
        }
        if npc.dominated {
            npc.target = None;
            npc.state = NpcState::Idle;
            npc.weapon_drawn = false;
            firing = false;
            running = false;
            wish = DVec3::ZERO;
            if let Some((v, yaw)) = crate::tnmaugs::bot_drive(npc.blocker) {
                npc.yaw = yaw;
                if crate::tnmaugs::bot_hovers() {
                    // bIsHoverBot: MoveDominatedBot drives it in all three directions (no gravity while driven).
                    wish = v;
                    if let Some(b) = npc.body.as_mut() {
                        b.physics = imsim_core::movement::Physics::Climbing;
                    }
                } else {
                    wish = DVec3::new(v.x, v.y, 0.0);
                }
            }
        }
        // A medical/repair bot serving the player stands still with its arm raised.
        if service_pause_step(npc, &mut an, lvl, &me, dt) {
            wish = DVec3::ZERO;
            running = false;
            firing = false;
        }
        // AvoidingProjectiles: run clear of a live grenade first, whatever else is going on.
        if let Some(w) = avoid_projectiles_step(npc, lvl, &me, dt) {
            wish = w;
            running = true;
            firing = false;
        }
        state_cleanup(npc);
        pawn_logs(npc, lvl, &blockers, now, dt, wish, ai_log, state_before);
        crouch_resize(npc, &mut deco, lvl, &mut blockers);
        // Move: walking pace for orders, full speed in combat.
        let params = move_params(npc, running);
        // State OpeningDoor (door_wait_step).
        if let Some((w, r)) = door_wait_step(npc, lvl, &mv, dt, deco.body.location) {
            wish = w;
            running = running || r;
        }
        if npc.reseat {
            npc.reseat = false;
            if !npc.sitting && npc.orders == Orders::Sitting {
                sit_down(lvl, npc, &mut deco, &lvl.actors[npc.actor].props);
                if npc.sitting {
                    blockers.list[npc.blocker].height = npc.params.height;
                }
            }
        }
        let solid = SolidCx { lvl, mv: &mv, player_cyl, player_dead: ph.dead, carrying: &carrying, movers_moving };
        let (before, mut moved, vel) = tick_body(npc, &mut deco, &mut blockers, &solid, solid_buf, &params, wish, dt);
        // The Nameless Mod's Radish Adventure: TNMPawn / TNMRobot.Tick holds them on the course's line.
        if crate::radish::active() {
            crate::radish::pawn_lock(&lvl.actors[npc.actor], &mut moved);
        }
        let speed = after_move(npc, lvl, &mv, before, moved, vel, wish, dt);
        // Placed into a copy and written only when it differs: a write marks the pawn and every part under it
        // changed (propagated and sent to the render world again), and most pawns stand still.
        let mut placed = *tf;
        place_pawn(npc, &mut deco, &mut placed, &mut blockers, moved);
        if env_on!("DXVIEW_PLACELOG") {
            place_log(&tf, &placed, wish);
        }
        tf.set_if_neq(placed);
        if walk_test.is_some() {
            nav_log(npc, lvl, *test_clock, dt, moved);
        }
        animate_pawn(npc, &mut an, &level, &pose, firing, running, speed, dt);
    }
    pawn_hits.0.extend(new_hits);
    noises.0.extend(new_noises);
    *heard_buf = heard;
}

/// Everything heard since last frame, gathered into the kept buffer: the queued noises and Smarter AI's.
fn gather_heard(heard_buf: &mut Vec<Noise>, noises: &mut Vec<Noise>) -> Vec<Noise> {
    let mut heard: Vec<Noise> = std::mem::take(heard_buf);
    heard.clear();
    heard.append(noises);
    heard.extend(crate::smartai::take_noises());
    // The Nameless Mod's AIEventTriggers listen for the same events.
    if crate::tnmmode::active() {
        for n in &heard {
            let kind = match n.kind {
                NoiseKind::Distress => "distress",
                NoiseKind::WeaponFire => "weaponfire",
                _ => "loudnoise",
            };
            crate::tnmtriggers::ai_event(kind, n.pos, n.radius as f64);
            if kind == "weaponfire" {
                crate::tnmtriggers::ai_event("loudnoise", n.pos, n.radius as f64);
            }
        }
    }
    heard
}

/// The hits queued on pawns since last frame, by blocker (in the order they came).
fn hits_by_pawn(
    pawn_hits: &mut Vec<crate::damage::PawnHit>,
) -> std::collections::HashMap<usize, Vec<crate::damage::PawnHit>> {
    let mut hits_by: std::collections::HashMap<usize, Vec<crate::damage::PawnHit>> =
        std::collections::HashMap::new();
    for h in pawn_hits.drain(..) {
        hits_by.entry(h.blocker).or_default().push(h);
    }
    hits_by
}

/// This frame's clock for the AI. Returns (dt, now).
fn npc_clock(walk_test: bool, time: &Time, test_clock: &mut f32) -> (f32, f32) {
    // Automated tests run the simulation at a fixed 60 Hz regardless of frame rate.
    let dt = if walk_test {
        1.0 / 60.0
    } else {
        time.delta_secs().min(0.1)
    };
    *test_clock += dt;
    let now = if walk_test {
        *test_clock
    } else {
        time.elapsed_secs()
    };
    (dt, now)
}

/// The player as the pawns see them this frame: (eye, centre, view yaw, collision cylinder).
fn player_view(cam: &Transform, player: &Player) -> (DVec3, DVec3, f64, Cylinder) {
    let eye_b = cam.translation;
    let player_eye = {
        let u = dx_level::bevy_to_ue(eye_b.to_array());
        DVec3::new(u[0] as f64, u[1] as f64, u[2] as f64)
    };
    let player_center = player.body.location;
    let player_yaw = {
        let f = cam.forward().as_vec3();
        (f.z as f64).atan2(f.x as f64)
    };
    let player_cyl = Cylinder {
        center: player_center,
        radius: player.params.radius,
        height: player.params.height,
        actor: usize::MAX,
    };
    (player_eye, player_center, player_yaw, player_cyl)
}

/// Snapshot of pawns for target selection and distress calls: kept between frames and copied into in place
/// (clone_from reuses every string and table), so it costs no allocations once warm.
fn fill_snaps<'a>(snaps: &mut Vec<Snap>, pawns: impl Iterator<Item = (&'a Npc, &'a Deco)>) {
    let mut count = 0;
    for (n, d) in pawns {
        if snaps.len() <= count {
            snaps.push(Snap::default());
        }
        let s = &mut snaps[count];
        count += 1;
        s.blocker = n.blocker;
        s.alliance.clone_from(&n.alliance);
        s.dead = n.state == NpcState::Dead;
        s.target = n.target;
        s.last_seen = n.last_seen;
        s.enemy_timeout = n.enemy_timeout;
        s.alliances.clone_from(&n.alliances);
        // A ragdolled body is found where it lies now (dragged off and hidden, it's no longer where the pawn fell).
        s.pos = if s.dead { crate::ragdoll::body_spot(n.blocker, d.body.location).unwrap_or(d.body.location) } else { d.body.location };
        s.emit_carcass = n.emit_carcass && !n.carried;
        s.any_body = n.state == NpcState::Dead && !n.carried && !n.hp_body.robot && !n.animal;
        s.meat = n.state == NpcState::Dead && !n.carried && !n.hp_body.robot;
        s.killer_alliance.clone_from(&n.killer_alliance);
        s.on_ground = d.body.physics != imsim_core::body::BodyPhysics::Falling;
        s.vel = d.body.velocity;
        s.height = d.body.height;
        s.bind.clone_from(&n.bind_name);
        s.disabled = n.hp_body.robot && n.emp_hp <= 0.0;
        s.net_player = n.net_player;
        s.yaw = n.yaw;
        s.stunned = matches!(n.state, NpcState::Stunned(_) | NpcState::RubbingEyes(_));
        s.on_fire = n.on_fire.is_some();
        s.wrange = n.weapon.as_ref().map(|w| {
            let (a, b, _) = w.ranges();
            (a, b)
        });
        s.robot = n.hp_body.robot;
        s.talking = crate::consys::conversing(n.blocker).is_some();
        s.combat = match n.state {
            NpcState::Attacking | NpcState::Surprised(_) => 2,
            NpcState::Alerting => 3,
            NpcState::Fleeing | NpcState::Burning => 0,
            _ => u8::from(n.weapon.is_some() && n.weapon_drawn),
        };
    }
    snaps.truncate(count);
}

/// The tags of living pawns in a conversation, and their orders put back for later (ConvOrders).
fn defer_busy_orders<'a>(
    pawn_orders: &[crate::triggers::PawnOrder],
    lvl: &dx_level::Level,
    npcs: impl Iterator<Item = &'a Npc>,
) -> std::collections::HashSet<String> {
    // (Only worked out on a frame with orders to hand out.)
    let busy_tags: std::collections::HashSet<String> = if pawn_orders.is_empty() {
        Default::default()
    } else {
        npcs.filter(|n| n.state != NpcState::Dead && crate::consys::conversing(n.blocker).is_some())
            .map(|n| actor_tag(&lvl.actors[n.actor]).to_ascii_lowercase())
            .collect()
    };
    crate::triggers::defer_orders(
        pawn_orders
            .iter()
            .filter(|o| matches!(o, crate::triggers::PawnOrder::Orders { tag, .. } if busy_tags.contains(&tag.to_ascii_lowercase())))
            .cloned()
            .collect(),
    );
    busy_tags
}

/// The pawn's state code for this frame: the passive states' timers (TakingHit, RubbingEyes, Stunned, Surprised),
/// orders or a conversation when Idle, Seeking, and the Burning / Fleeing / Alerting / Attacking states.
/// Returns (wish, running, firing).
/// uc: ScriptedPawn.TakingHit:Begin, ScriptedPawn.RubbingEyes:RubEyes, ScriptedPawn.Stunned:Begin, ScriptedPawn.Attacking:Surprise, ScriptedPawn.Seeking.Tick, ScriptedPawn.Conversation:Begin
fn act_state(npc: &mut Npc, an: &mut Animated, cx: &mut ActCx, con_look: Option<Option<DVec3>>) -> (DVec3, bool, bool) {
    let (lvl, me, my_eye, player_center, now, dt) = (cx.lvl, cx.me, cx.my_eye, cx.player_center, cx.now, cx.dt);
    let mut wish = DVec3::ZERO;
    let mut running = false;
    let mut firing = false;
    match npc.state {
        NpcState::Dead => {}
        NpcState::TakingHit(t) => {
            let t = t - dt;
            npc.state = if t > 0.0 {
                NpcState::TakingHit(t)
            } else if npc.target.is_some() && npc.fear_flee {
                NpcState::Fleeing
            } else if npc.target.is_some() {
                NpcState::Attacking
            } else {
                NpcState::Idle
            };
            if t <= 0.0 {
                npc.anim = "";
            }
        }
        NpcState::RubbingEyes(t) => {
            npc.weapon_drawn = false;
            let t = t - dt;
            if t > 0.0 {
                npc.state = NpcState::RubbingEyes(t);
            } else {
                // RubEyesStop, then back to whatever comes next (the fight, usually).
                let ma = &lvl.mesh_actors[an.mesh_actor];
                let stop = ma
                    .anim
                    .as_ref()
                    .and_then(|a| Clip::named(&a.mesh, "RubEyesStop", false));
                let len = stop
                    .as_ref()
                    .map(|c| (c.frames as f32 - 1.0).max(1.0) / c.rate.max(1.0) + 0.1)
                    .unwrap_or(0.1);
                if let Some(c) = stop {
                    an.clip = Some(c);
                    npc.anim = "RubEyesStop";
                }
                npc.last_seen = now;
                npc.state = NpcState::TakingHit(len);
            }
        }
        NpcState::Stunned(t) => {
            npc.weapon_drawn = false;
            let t = t - dt;
            if t <= 0.0 {
                npc.state = if npc.target.is_some() {
                    NpcState::Surprised(0.3)
                } else {
                    NpcState::Idle
                };
                npc.last_seen = now;
                npc.anim = "";
            } else {
                npc.state = NpcState::Stunned(t);
            }
        }
        NpcState::Idle => {
            if let Some(look) = con_look {
                // Conversation / FirstPersonConversation: stand still, look at whoever's talking - a seated pawn
                // only within 30 degrees either side of its seat's facing.
                npc.route = None;
                if let Some(l) = look {
                    let to = l - me.center;
                    let mut want = to.y.atan2(to.x);
                    if npc.sitting {
                        let limit = 30f64.to_radians();
                        let off = (want - npc.home_yaw + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI;
                        want = npc.home_yaw + off.clamp(-limit, limit);
                    }
                    npc.yaw = turn_toward(npc.yaw, want, npc.yaw_rate * dt as f64);
                }
            } else {
                let sees = npc.orders == Orders::WaitingFor
                    && lvl
                        .collision
                        .trace(my_eye, player_center, DVec3::ZERO)
                        .fraction
                        >= 1.0;
                // uc: ScriptedPawn.StartUp.Tick
                // Spec (our words): still starting up, the pawn stands where it was placed; being seen on screen
                // within the last second starts it at once.
                if npc.start_in > 0.0 && cx.now - npc.last_rendered <= 1.0 {
                    npc.start_in = 0.0;
                }
                // Spec (our words): a wanderer nobody has seen in the last 5 s stays where it is; the original lets
                // such a pawn sleep until it comes into view (traced: none of 22 out-of-sight wanderers on Battery
                // Park and UNATCO HQ walked in a minute; the same pawns watched from close by wander at once).
                // Patrols are not held this way (traced: far-off patrols keep walking).
                let asleep = npc.orders == Orders::Wandering
                    && cx.now - npc.last_rendered > 5.0
                    && !(crate::netplay::active() && crate::netplay::remote_near(me.center, 2500.0));
                if npc.start_in > 0.0 {
                    npc.start_in -= dt;
                } else if asleep {
                } else if npc.meal.is_some() {
                    wish = eat_step(npc, an, lvl, &me, cx.blood, dt);
                } else {
                    let (w, run) = do_orders(lvl, npc, me.center, dt, player_center, sees);
                    wish = w;
                    running = run;
                }
            }
        }
        NpcState::Seeking => {
            npc.weapon_drawn = true;
            let (w, run) = do_seek(lvl, npc, &me, my_eye, cx.world, dt, now);
            wish = w;
            running = run;
        }
        NpcState::Surprised(t) => {
            // Stand up from a chair, draw the weapon and turn to face the threat.
            if npc.sitting {
                npc.sitting = false;
                npc.seat = None;
                if let Some(b) = npc.body.as_mut() {
                    b.physics = Physics::Falling;
                }
            }
            npc.weapon_drawn = true;
            npc.route = None;
            npc.pause = 0.0;
            let to = npc.last_pos - me.center;
            npc.yaw = turn_toward(npc.yaw, to.y.atan2(to.x), npc.yaw_rate * dt as f64);
            let t = t - dt;
            npc.state = if t <= 0.0 {
                NpcState::Attacking
            } else {
                NpcState::Surprised(t)
            };
        }
        NpcState::Burning => {
            (wish, running, firing) = burning_state(npc, an, cx);
        }
        NpcState::Fleeing => {
            (wish, running, firing) = fleeing_state(npc, an, cx);
        }
        NpcState::Alerting => {
            (wish, running, firing) = alerting_state(npc, an, cx);
        }
        NpcState::Attacking => {
            (wish, running, firing) = attack_state(npc, an, cx);
        }
    }
    (wish, running, firing)
}

/// Put these in the pawn's pockets: weapons, ammo.
fn stock(npc: &mut Npc, lvl: &dx_level::Level, assets: &mut RuntimeAssets, items: &[(String, i32)]) {
        // InitializeInventory: Count copies of each entry; ammo adds Count x AmmoAmount; a weapon whose AmmoName
        // isn't carried gets a default box of it.
        for (path, count) in items {
            {
                let class = path.rsplit('.').next().unwrap_or("");
                if *count <= 0 || class.is_empty() || class == "None" {
                    continue;
                }
                if class.starts_with("Ammo") {
                    if npc.ammo.is_none() {
                        npc.ammo = Some(class.to_string());
                    }
                    let per = match find(&assets.classes.defaults(class), "AmmoAmount") {
                        Some(Value::Int(n)) => *n,
                        _ => 1,
                    };
                    match npc.ammo_left.iter_mut().find(|e| e.0 == class) {
                        Some(e) => e.1 += per * count,
                        None => npc.ammo_left.push((class.to_string(), per * count)),
                    }
                }
                if class.starts_with("Weapon") && !npc.arsenal.iter().any(|w| w.class == class)
                {
                    let d = assets.classes.defaults(class);
                    if let Some(mut w) = weapon_stats(class, &d) {
                        w.fill_projectile(&mut assets.classes);
                        // An overhaul may give its people other ranges than the player has.
                        if w.instant {
                            if let Some([_, acc, max]) = crate::scripts::wits::ranges(&fighter(npc, &lvl.actors[npc.actor].class, DVec3::ZERO), class) {
                                (w.accurate_range, w.max_range) = (acc, max);
                            }
                        }
                        // The Nameless Mod's Legendary mode: a pawn's weapon rolls too, and each attribute makes
                        // its owner a little more of a legend (RollForLegendary's TNMPawn(Owner) part: steadier
                        // aim, less damage taken - TnmBody.legendary_count).
                        if crate::legendary::on() && crate::classtree::is_a(class, "TNMWeapon") && npc.hp_body.tnm.is_some() {
                            let mask = crate::legendary::roll(&d, lvl.mission_number());
                            if mask != 0 {
                                crate::legendary::apply_stats(&mut w, mask, true);
                                let n = mask.count_ones();
                                npc.base_accuracy -= 0.1 * n as f32;
                                if let Some(t) = npc.hp_body.tnm.as_mut() {
                                    t.legendary_count += n;
                                }
                                crate::legendary::note_pawn_weapon(&lvl.actors[npc.actor].class, class, mask);
                                println!("LEGENDARY {} carries a legendary {class}", lvl.actors[npc.actor].name);
                            }
                        }
                        npc.arsenal.push(std::sync::Arc::new(w));
                    }
                }
            }
        }
        for i in 0..npc.arsenal.len() {
            let w = npc.arsenal[i].clone();
            if let Some(a) = w.ammo_class.clone() {
                if npc.ammo_class_for(&w) == Some(a.as_str())
                    && !npc.ammo_left.iter().any(|e| e.0 == a)
                {
                    let per = match find(&assets.classes.defaults(&a), "AmmoAmount") {
                        Some(Value::Int(n)) => *n,
                        _ => 1,
                    };
                    npc.ammo_left.push((a, per));
                }
            }
        }
}

/// Lazy setup on the pawn's first frame: weapon from InitialInventory, ammo, seat, the walking body once landed.
/// uc: ScriptedPawn.InitializeInventory, ScriptedPawn.AddInitialInventory, ScriptedPawn.SetupWeapon
fn lazy_init(npc: &mut Npc, deco: &mut Deco, lvl: &dx_level::Level, assets: &mut RuntimeAssets, blockers: &mut Blockers) {
    if npc.inited && !npc.handed.is_empty() {
        // Handed something by a script.
        let new = std::mem::take(&mut npc.handed);
        stock(npc, lvl, assets, &new);
        npc.given.extend(new);
        npc.switch_to_best_weapon(None);
    }
    if !npc.inited {
        npc.inited = true;
        // uc: ScriptedPawn.StartUp:Begin
        // Spec (our words): a pawn coming into the level holds still for a random 0.2 to 1.2 s before it first
        // follows its orders (traced: patrols on Liberty Island set off about 1.5 s after the map loads).
        npc.start_in = 0.2 + npc.rand();
        let a = &lvl.actors[npc.actor];
        npc.nightmare = crate::tnmmode::difficulty().is_some_and(|d| d.nightmare) && crate::classtree::is_a(&a.class, "TNMPawn");
        npc.no_two_handed = crate::classtree::is_a(&a.class, "AnnaNavarre") || crate::classtree::is_a(&a.class, "MJ12Commando");
        let first: Vec<(String, i32)> = a.props.iter().filter_map(|x| match &x.value {
            Value::Item(p, n) if x.name == "InitialInventory" => Some((p.clone(), *n)),
            _ => None,
        }).collect();
        stock(npc, lvl, assets, &first);
        // SetupWeapon: the first weapon given is the one drawn until a fight picks the best.
        if let Some(w) = npc.arsenal.first().cloned() {
            let left = if npc_finite_ammo() { npc.ammo_class_for(&w).map(|a| npc.ammo_count(a)).unwrap_or(i32::MAX) } else { i32::MAX };
            npc.loaded = if w.reload_count == 0 {
                1
            } else {
                (w.reload_count as i32).min(left).max(0) as u32
            };
            npc.weapon = Some(w);
            npc.switch_to_best_weapon(None);
        }
        // uc: ScriptedPawn.Sitting:Begin
        // Spec (our words): a pawn ordered to sit starts where the map placed it and walks over to its seat like any
        // other trip, sitting down on arrival (traced: Liberty Island's seated pawns walk ~130 units to their
        // chairs once their start-up wait is over). orders_back_to_seat does the walk and sets `reseat`.
        if env_on!("DXVIEW_SEAT_AT_START") && npc.orders == Orders::Sitting {
            sit_down(lvl, npc, deco, &a.props);
            if npc.sitting {
                blockers.list[npc.blocker].height = npc.params.height;
            }
        }
        if crate::tnmpawn::kind(&a.class) == "Gray" {
            npc.aura = Some((
                fv(&a.props, "DamageRadius", 256.0) as f64,
                fv(&a.props, "damageInterval", 1.0),
                fv(&a.props, "DamageAmount", 10.0),
            ));
        }
    }
}

/// What `attack_state` reads and writes besides the pawn.
struct ActCx<'a> {
    lvl: &'a dx_level::Level,
    senses: &'a Senses<'a>,
    blockers: &'a Blockers,
    world: &'a World<'a>,
    hp: &'a PawnHealth,
    player: &'a Player,
    player_cyl: &'a Cylinder,
    carrying: &'a crate::carry::Carrying,
    walk_test: Option<&'a crate::WalkTest>,
    player_center: DVec3,
    player_yaw: f64,
    now: f32,
    dt: f32,
    me: Cylinder,
    my_eye: DVec3,
    ph: &'a mut PlayerHealth,
    alarms: &'a mut crate::alarms::Alarms,
    weapon_drops: &'a mut WeaponDrops,
    deco_hits: &'a mut crate::destruct::DecoHits,
    launches: &'a mut crate::projectiles::Launches,
    blood: &'a mut crate::effects::BloodFx,
    new_hits: &'a mut Vec<crate::damage::PawnHit>,
    new_noises: &'a mut Vec<Noise>,
}

/// OrdersTrigger / AllianceTrigger / mission-script orders for this pawn (by Tag, class or BindName); orders for a
/// pawn in a conversation wait (`busy_tags`).
/// uc: ScriptedPawn.SetOrders, ScriptedPawn.ChangeAlly, ScriptedPawn.SetAlliance
fn apply_pawn_orders(
    npc: &mut Npc,
    lvl: &dx_level::Level,
    pawn_orders: &[crate::triggers::PawnOrder],
    busy_tags: &std::collections::HashSet<String>,
    player_center: DVec3,
    now: f32,
) {
    // uc: ScriptedPawn.FollowOrders (placed orders that need the order actor, on the first tick)
    if let Some((orders, tag)) = npc.pending_orders.take() {
        npc.set_orders(lvl, &orders, &tag, player_center, now);
    }
    let my_tag = actor_tag(&lvl.actors[npc.actor]);
    for o in pawn_orders {
        match o {
            crate::triggers::PawnOrder::Orders {
                tag,
                orders,
                orders_tag,
            } if tag.eq_ignore_ascii_case(my_tag)
                && !busy_tags.contains(&my_tag.to_ascii_lowercase()) =>
            {
                npc.set_orders(lvl, orders, orders_tag, player_center, now);
            }
            crate::triggers::PawnOrder::Script { sel, orders, orders_tag }
                if sel_hit(sel, &lvl.actors[npc.actor].class, &npc.bind_name, my_tag, npc.actor) =>
            {
                npc.set_orders(lvl, orders, orders_tag, player_center, now);
            }
            crate::triggers::PawnOrder::Ally { sel, alliance, level, permanent }
                if sel_hit(sel, &lvl.actors[npc.actor].class, &npc.bind_name, my_tag, npc.actor) =>
            {
                npc.alliances.change_ally(alliance, *level, *permanent, false);
                if !npc.hates("Player") && npc.target == Some(Target::Player) {
                    npc.target = None;
                }
            }
            crate::triggers::PawnOrder::Alliance {
                tag,
                alliance,
                list,
            } if tag.eq_ignore_ascii_case(my_tag) => {
                if !alliance.is_empty() {
                    npc.alliance = alliance.clone();
                    npc.alliances.own = alliance.clone();
                    npc.alliances.change_ally(alliance, 1.0, true, false);
                }
                for (n, l, perm) in list {
                    npc.alliances.change_ally(n, *l, *perm, false);
                }
                if !npc.hates("Player") && npc.target == Some(Target::Player) {
                    npc.target = None;
                    if npc.state == NpcState::Attacking
                        || matches!(npc.state, NpcState::Surprised(_))
                    {
                        npc.state = NpcState::Idle;
                    }
                }
            }
            _ => {}
        }
    }
}

thread_local! {
    /// A stun glove's blow: how long the pawn it lands on stays stunned (None = the prod's 15 s).
    static FIST_STUN: std::cell::Cell<Option<f32>> = const { std::cell::Cell::new(None) };
}

pub fn reset_level() {
    if let Ok(mut v) = DOOR_FROBBED.lock() {
        *v = None;
    }
    if let Ok(mut v) = WORLD.lock() {
        v.clear();
    }
    if let Ok(mut v) = TAKEN.lock() {
        v.clear();
    }
}
