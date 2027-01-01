//! The pawn itself: its state, its settings from the class and the map, and what it can be asked.

use super::*;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum NpcState {
    /// Following orders.
    Idle,
    /// Spotted an enemy; reacts when the timer runs out.
    Surprised(f32),
    Attacking,
    /// Playing a hit reaction (ScriptedPawn TakingHit); seconds left.
    TakingHit(f32),
    /// Riot prod / stun weapons (ScriptedPawn Stunned): twitching for this many more seconds.
    Stunned(f32),
    /// Tear gas / pepper spray (ScriptedPawn RubbingEyes): RubEyesStart, RubEyes for 15 s, RubEyesStop; seconds left.
    RubbingEyes(f32),
    /// Investigating something seen, heard or lost (ScriptedPawn Seeking); details in `Npc::seek`.
    Seeking,
    /// On fire (ScriptedPawn Burning): panics and runs about until the fire goes out.
    Burning,
    /// ScriptedPawn Fleeing: badly hurt (Health <= MinHealth or a limb gone) or out of ammo; runs for cover until
    /// the enemy has been out of sight for FearSustainTime.
    Fleeing,
    /// ScriptedPawn Alerting: running to an alarm unit to push it (RaiseAlarm before attacking or before fleeing).
    Alerting,
    Dead,
}

impl NpcState {
    /// The original's name for it.
    pub fn script_name(&self) -> &'static str {
        match self {
            NpcState::Idle => "Standing",
            NpcState::Surprised(_) | NpcState::Attacking => "Attacking",
            NpcState::TakingHit(_) => "TakingHit",
            NpcState::Stunned(_) => "Stunned",
            NpcState::RubbingEyes(_) => "RubbingEyes",
            NpcState::Seeking => "Seeking",
            NpcState::Burning => "Burning",
            NpcState::Fleeing => "Fleeing",
            NpcState::Alerting => "Alerting",
            NpcState::Dead => "Dying",
        }
    }
}

/// Why a pawn is seeking (ScriptedPawn.ESeekType).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SeekKind {
    /// Glimpsed an enemy (EnemyReadiness passed SightPercentage): turn and look.
    Sight,
    /// Heard one (LoudNoise): go and look.
    Sound,
    /// Lost one in a fight (post-combat search).
    Guess,
    /// Found a body (CheckCarcassPresence): go and look at it.
    Carcass,
}

/// Where in the Seeking state script the pawn is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SeekPhase {
    /// Begin: PickDestination.
    Begin,
    /// GoToLocation: walking/running toward `dest`.
    Go,
    /// Guess searches run on a bit past where the enemy was.
    Overshoot(DVec3),
    /// TurnToLocation.
    Turn,
    /// Sleep(3..4.5 s) after turning.
    Wait(f32),
    /// LookAround (cut short when something new turns up).
    Look(f32),
}

#[derive(Debug, Clone)]
pub struct Seek {
    pub kind: SeekKind,
    /// LastSeenPos.
    pub pos: DVec3,
    /// destLoc.
    pub dest: DVec3,
    /// bSeekLocation: still heading for `pos` (as opposed to poking around nearby).
    pub located: bool,
    pub phase: SeekPhase,
    pub post_combat: bool,
}

/// What a pawn does when nothing is going on (ScriptedPawn.Orders).
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Orders {
    Standing,
    Patrolling,
    Wandering,
    Sitting,
    /// RunningTo / GoingTo: to the OrderTag actor (`order_goal`), or the player, then Standing there.
    RunningTo,
    GoingTo,
    /// WaitingFor: stand until the player is in sight, then run to him.
    WaitingFor,
    /// Following: keep within 180 of the order actor (the player when untagged) for good, backing off when closer
    /// than 60 for a second.
    Following,
    /// Dancing: at home, facing the home direction, looping Dance; now and then a full turn in quarter turns.
    Dancing,
    /// Shadowing: tailing the player (or the order actor) from a distance, stopping to stare when he can see it.
    Shadowing,
}

/// A target: the player or another pawn (blocker index).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Target {
    Player,
    Pawn(usize),
}

/// A path being followed: nav point indices still to visit, then the goal itself.
#[derive(Debug, Clone, Default)]
pub struct Route {
    pub goal: DVec3,
    pub nodes: Vec<usize>,
    /// Re-plan after this many seconds (targets move).
    pub age: f32,
    /// Progress watchdog.
    pub check_pos: DVec3,
    pub check_time: f32,
    pub stuck: u32,
    /// Planned over the path network even though a straight line looked clear.
    pub forced: bool,
    /// The straight line turned out to be blocked; plan over the network instead.
    pub needs_graph: bool,
}

/// Attacking's labels, as far as firing goes (see Npc::atk_phase).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AtkPhase {
    /// RunToRange: TurnToward(enemy) before moving or firing (bCanFire false).
    TurnFirst,
    /// RunToRange's move loop (bCanFire true: strafers fire facing the enemy, the rest within FireAngle).
    Moving,
    /// Fire: stopped, TweenToShoot(0.15) and TurnToward before ContinueFire.
    Settle(f32),
    /// ContinueFire: a shot whenever the weapon is ready, turning toward the enemy between shots.
    Firing,
}

/// ScriptedPawn state OpeningDoor.
#[derive(Clone, Debug)]
pub struct DoorWait {
    pub mover: usize,
    /// FindBackupPoint's destLoc (or where we stand).
    pub back_to: DVec3,
    pub t: f32,
    /// FrobDoor done (Frob before backing up when the door doesn't encroach, after it when it does).
    pub frobbed: bool,
    pub encroaches: bool,
}

#[derive(Component)]
#[require(Afflictions)]
pub struct Npc {
    pub actor: usize,
    pub blocker: usize,
    /// Multiplayer: driven from the network (a pawn the host runs, seen by a joiner, or a player's body) - no
    /// mind of its own here; `netplay` fills it in each frame and `puppet_step` places and poses it.
    pub net: Option<Box<crate::netplay::NetPose>>,
    /// Multiplayer: this pawn is a player's body (JCDouble), that player's id.
    pub net_player: Option<u8>,
    /// Multiplayer (host): shots fired (wrapping), sent so the joiners hear them.
    pub net_shots: u8,
    pub alliance: String,
    /// (alliance, level -1..1): below -0.5 is an enemy, as ScriptedPawn.GetAllianceType reads it.
    /// AlliancesEx (imsim_core::alliance): feelings toward other alliances, agitation from provocations.
    pub alliances: imsim_core::alliance::AllianceTable,
    pub state: NpcState,
    pub target: Option<Target>,
    pub last_seen: f32,
    pub last_pos: DVec3,
    pub yaw: f64,
    pub body: Option<Character>,
    pub params: MoveParams,
    pub weapon: Option<std::sync::Arc<WeaponStats>>,
    pub inited: bool,
    pub loaded: u32,
    pub shot_timer: f32,
    pub reload_timer: f32,
    pub sight_radius: f64,
    /// bTickVisibleOnly: away from the player and not drawn lately, other pawns go unchecked (ScriptedPawn.Tick:
    /// bCheckOther false beyond 600 when LastRendered() >= 5, bCheckPlayer false beyond 2500) - NPC fights
    /// wait for the player to see them (Battery Park's terrorists vs the troops on the wall, the intro).
    pub tick_visible: bool,
    /// Game time this pawn was last on screen (LastRenderTime), checked every 0.2 s.
    pub last_rendered: f32,
    /// Seconds left before a newly placed pawn first follows its orders (0 once it has started).
    pub start_in: f32,
    pub render_check: f32,
    pub fov_cos: f64,
    /// Pawn.AspectRatio (horizontal / vertical): the vertical field of view is AIHorizontalFov / AspectRatio
    /// (160 / 2.3 = 70 degrees for ScriptedPawns) - tangent of half of it, looking level.
    pub vfov_tan: f64,
    /// Pawn.MinAngularSize = tan(AngularResolution / 2): the smallest a target may look (its radius over the
    /// distance) to be made out at all - one degree across, about 2,300 units for a 20-unit-wide person.
    pub min_ang_tan: f64,
    pub base_accuracy: f32,
    pub surprise: f32,
    pub enemy_timeout: f32,
    /// Seconds with the same enemy (EnemyTimer): past 5 the pawn weighs up who to fight again.
    pub enemy_timer: f32,
    pub yaw_rate: f64,
    pub anim: &'static str,
    pub think: f32,
    pub seed: u64,
    // Orders.
    pub orders: Orders,
    pub order_tag: String,
    /// Where RunningTo / GoingTo head (None: the player).
    pub order_goal: Option<DVec3>,
    pub walk_frac: f64,
    pub walk_anim_mult: f32,
    pub run_anim_mult: f32,
    pub restlessness: f32,
    pub wanderlust: f32,
    /// Standing CollisionHeight; crouching shrinks it to 0.65 of that (StartCrouch / SetBasedPawnSize).
    pub stand_height: f64,
    /// A melee swing under way: seconds until its HandToHandAttack notify lands the blow.
    pub melee_wait: Option<f32>,
    pub keep_drawn: bool,
    /// bUseFallbackWeapons: knives etc. compete with guns on equal terms (Howard Strong).
    pub use_fallback: bool,
    /// The weapon is out (drawn) right now.
    pub weapon_drawn: bool,
    pub home: DVec3,
    pub home_yaw: f64,
    /// Home base (ScriptedPawn.InitializeHomeBase): HomeTag 'Start' (the default) makes where it was placed home;
    /// another tag looks for that HomeBase actor (its location, rotation and Extent). Wandering stays within
    /// HomeExtent of it (and in sight of it); bDefendHome also keeps combat moves inside.
    pub use_home: bool,
    pub home_extent: f64,
    pub defend_home: bool,
    /// Where the current fight started (set on the first Attacking tick): robots keep within HomeExtent of it.
    pub combat_anchor: Option<DVec3>,
    /// Animals wander to random spots (AIPickRandomDestination) instead of path nodes.
    pub animal: bool,
    pub wander_goal: Option<DVec3>,
    pub patrol_dest: Option<usize>,
    /// Waiting at a patrol/wander point: seconds left and the direction to face.
    pub pause: f32,
    pub pause_yaw: Option<f64>,
    pub route: Option<Route>,
    pub sitting: bool,
    /// The seat sat on (Sitting: SetBase(SeatActor)): its actor, the blocker found for it (looked up once), and
    /// where the pawn's cylinder centre sits relative to the seat's - the pawn follows the seat as it settles or
    /// is pushed, as a based actor does.
    pub seat: Option<(usize, Option<usize>, DVec3)>,
    pub orders_failed: bool,
    /// Per-body-part health.
    pub hp_body: crate::damage::Body,
    /// No new pain animation until this runs out (ScriptedPawn.TakeHitTimer).
    pub take_hit_timer: f32,
    /// Knocked out rather than killed.
    pub knocked_out: bool,
    /// Carcass has been searched (its inventory taken).
    pub searched: bool,
    /// A shot went off this frame (play the shoot animation once).
    pub just_fired: bool,
    // Senses (ScriptedPawn CheckEnemyPresence / CheckCycle / UpdateReactionLevel).
    /// EnemyReadiness 0..1: >= SightPercentage starts a sight search, 1 means attack.
    pub readiness: f32,
    /// ReactionLevel 0..1: how ready to act once an enemy is confirmed (the surprise pause is what's left of it).
    pub reaction: f32,
    /// CycleTimer: seconds readiness holds after losing sight before decaying.
    pub sustain: f32,
    /// CyclePeriod: time since the last perception cycle.
    pub cycle: f32,
    pub vis_threshold: f32,
    pub hear_threshold: f32,
    pub sight_pct: f32,
    pub react_presence: bool,
    pub react_loud: bool,
    pub react_shot: bool,
    pub react_distress: bool,
    pub react_alarm: bool,
    pub react_carcass: bool,
    pub hate_carcass: bool,
    pub fear_carcass: bool,
    pub react_projectiles: bool,
    /// The rest of the bReact / bHate / bFear flags behind the reaction callbacks (UpdateReactionCallbacks).
    pub react_futz: bool,
    pub hate_shot: bool,
    pub fear_shot: bool,
    pub hate_weapon: bool,
    pub fear_weapon: bool,
    pub hate_hacking: bool,
    pub fear_hacking: bool,
    pub fear_alarm: bool,
    pub fear_distress: bool,
    pub fear_injury: bool,
    pub fear_indirect_injury: bool,
    pub hate_indirect_injury: bool,
    /// A melee weapon and the enemy out of reach: the closest it has got, and how long since it last got closer.
    pub melee_best: f64,
    pub melee_stuck: f32,
    /// FearLevel / FearTimer: civilians run once something scares them enough (IsFearful).
    pub fear: imsim_core::reactions::Fear,
    /// FutzTimer: at most one futz bark every 2 s.
    pub futz_timer: f32,
    /// The current flight is from fear (the enemy needn't be hostile; it ends when no longer fearful).
    pub fear_flee: bool,
    /// bCower: fleeing pawns crouch and cover up where they are (CowerBegin / Cowering / CowerEnd).
    pub cower: bool,
    /// Seconds to the next sight check of continuous stimuli (a drawn weapon, a tool at work).
    pub stim_check: f32,
    pub avoid_harm: bool,
    /// RaiseAlarm: 0 before attacking, 1 before fleeing, 2 never.
    pub raise_alarm: u8,
    /// AlarmTimer: after an alarm (pushed or heard) don't go for another for 120 s.
    pub alarm_timer: f32,
    /// HandlingEnemy should consider Alerting first.
    pub alert_pending: bool,
    /// Enhancement (Bodies Raise Alarms): the body that sent this pawn to the alarm; it searches there after.
    pub body_alarm: Option<DVec3>,
    /// Alerting: (alarm index, seconds of the push animation left once there).
    pub alert: Option<(usize, f32)>,
    /// Bodies already reacted to (Carcasses[4], by blocker), and CarcassCheckTimer.
    pub carcasses_seen: Vec<usize>,
    pub carcass_check: f32,
    /// Seconds to the next look for the player's flashlight beams (CheckBeamPresence's 1 s timer).
    pub beam_check: f32,
    /// PotentialEnemyAlliance / PotentialEnemyTimer (bHateCarcass): the killers' alliance, hated on sight.
    pub potential_enemy: Option<(String, f32)>,
    /// For our body: KillerAlliance, and bEmitCarcass (killed, not knocked out, not a robot).
    pub killer_alliance: String,
    /// DeusExCarcass.KillerBindName: who killed it (the player is "JCDenton").
    pub killer_bind: String,
    /// GuntherHermann KillswitchActivated: seconds into the convulsions.
    pub killswitch: Option<f32>,
    pub emit_carcass: bool,
    /// AvoidingProjectiles: running from a live grenade until this many seconds pass.
    pub avoiding: f32,
    /// Bleeding (bCanBleed): bleedRate rises with damage taken and clots over ClotPeriod; drops fall more
    /// often the faster the pawn moves.
    pub can_bleed: bool,
    /// MedicalBot / RepairBot: seconds until it can serve again, and seconds left standing still with its arm out
    /// after serving (StandStill, 'Start' anim; then 'Stop' and back to orders).
    pub service_cooldown: f32,
    pub service_pause: f32,
    /// Animal.bFleeBigPawns: startled by big pawns heading its way (checked every 0.5 s while not fighting), it
    /// keeps stepping ~100 units clear of where they'll be (AvoidingPawn).
    pub flee_big: bool,
    /// CleanerBot: its Wandering sweeps the floor in a lawnmower pattern (PickDestination: 256 units along the minor
    /// direction, a step of 2 x CollisionRadius along the major one when blocked, each reversed when it fails),
    /// it wipes up decals under it every 0.3 s and it gets out of the way of pawns heading at it (AvoidingPawn).
    pub cleaner: bool,
    pub minor_dir: u8,
    pub major_dir: u8,
    /// Seconds spent on the current sweep leg (a leg blocked by a pawn is given up after 8 s).
    pub clean_time: f32,
    /// Stall watchdog: seconds wanting to move without moving, and legs given up in a row.
    pub stall: f32,
    /// bCanOpenDoors (animals can't).
    pub can_open_doors: bool,
    /// State OpeningDoor: the door (mover index) being opened, where to back up to, and the time spent.
    pub door: Option<DoorWait>,
    /// Standing still on the ground: seconds since the last full walking step, and where that step left it
    /// (tick_body skips the floor probe until something could have changed under it).
    pub rest_t: f32,
    pub rest_at: DVec3,
    pub stalls: u32,
    pub startle_timer: f32,
    /// Rat: every second, a 5% chance to squeak.
    pub squeak_timer: f32,
    pub food_scan: f32,
    pub dog_timer: f32,
    /// Leaving orders (or done fleeing with bLeaveAfterFleeing): gone once nobody has seen it for 5 seconds.
    pub disappear: bool,
    /// bLeaveAfterFleeing, and whether it has been fleeing.
    pub leave_after_fleeing: bool,
    pub fled: bool,
    pub vanishing: bool,
    /// Orders given during a conversation, held until it ends.
    pub conv_orders: Option<(String, String)>,
    /// Never the *2H poses (Anna, MJ12 commandos).
    pub no_two_handed: bool,
    /// Hostile to the player last frame (for the calming-down bark).
    pub hostile_to_player: bool,
    /// Cowering: seconds to the next think, a short scurry under way, the crouch-down played, time into it.
    pub cower_t: f32,
    pub cower_move: Option<DVec3>,
    pub cower_begun: bool,
    pub cower_since: f32,
    /// Damage a body has taken (bites); at the body's limit it comes apart.
    pub body_damage: f32,
    pub service_shown: bool,
    /// bCanCrouch / CrouchRate: on stopping to fire at a distant enemy, the pawn may drop to a crouch
    /// (CrouchShoot, 65% height) for at least 1-1.5 s.
    pub can_crouch: bool,
    /// Attacking's fire rules: bCanStrafe (runs facing the enemy and keeps firing), bMustFaceTarget (no shots on the
    /// move otherwise), FireAngle (else: fires on the move when the enemy is within FireAngle/2 degrees of the way it
    /// faces - robots, 60).
    pub can_strafe: bool,
    /// bCanSwim: a burning pawn that can swim makes for water within 2000 and is put out when it reaches it.
    pub can_swim: bool,
    pub must_face: bool,
    pub fire_angle: f32,
    /// Where Attacking's state code is: RunToRange's opening TurnToward, running to range, the Fire label's
    /// TweenToShoot (0.15 s) + TurnToward before the first shot, or ContinueFire.
    pub atk_phase: AtkPhase,
    /// Classic Attacking (attack_classic): the RunToRange leg under way is a FindPathToward walk over the path
    /// network (npc.route; else a point leg in smart.repos), the route's node count when it began, and the
    /// ContinueFire tick clock (PickDestination is asked once a game tick, here 30 times a second).
    pub atk_chase: bool,
    pub atk_nodes: usize,
    pub atk_tick: f32,
    /// Following: BackpedalTimer (< 0 = off) and the spot being walked to.
    pub backpedal: f32,
    pub follow_dest: Option<DVec3>,
    pub crouch_rate: f32,
    pub crouching: bool,
    pub crouch_timer: f32,
    /// Whether this stop to fire already rolled for a crouch.
    pub crouch_rolled: bool,
    /// BindName and bImportant: important pawns record <BindName>_Dead / _Unconscious flags when taken down.
    pub bind_name: String,
    pub important: bool,
    pub bleed_rate: f32,
    pub drop_counter: f32,
    pub clot_period: f32,
    pub hate_distress: bool,
    /// bHateInjury: being hurt is a provocation (IncreaseAgitation).
    pub hate_injury: bool,
    pub seek: Option<Seek>,
    /// SeekLevel: how many more places to search.
    pub seek_level: i32,
    /// Ammo carried for the weapon (InitialInventory), which picks the projectile for dart guns.
    pub ammo: Option<String>,
    /// This body is in the player's hands (POVCorpse).
    pub carried: bool,
    /// Robot.EMPHitPoints.
    pub emp_hp: f32,
    /// Every weapon carried (InitialInventory order) and the ammo left by class; `weapon` is the one in hand.
    pub arsenal: Vec<std::sync::Arc<WeaponStats>>,
    pub ammo_left: Vec<(String, i32)>,
    /// WeaponTimer: seconds since the last weapon change (sticks with a new choice for 5-10 s).
    pub weapon_timer: f32,
    pub switch_check: f32,
    /// ScriptedPawn.FireTimer: set to the weapon's AIFireDelay when it fires, counts down every tick.
    pub fire_timer: f32,
    /// In a fight an overhaul's rules know of, the shots fired by its last look at throwing a grenade, and whether it
    /// threw its flare (scripts/wits.rs).
    pub in_fight: bool,
    pub shots_told: u8,
    pub flared: bool,
    /// Killed with no death animation: replace the pawn with its CarcassType's mesh (carcass_swap_system).
    pub swap_carcass: Option<String>,
    /// Robot.CrazedTimer: seconds of reversed alliances left (scramble grenade).
    pub crazed: f32,
    /// TNM AugBot took this robot over (state 'dominated': it does nothing for itself; the player drives it).
    pub dominated: bool,
    /// The Nameless Mod's Nightmare mode on one of its own people (TNMPawn): runs at MaxDesiredSpeed 1.5, fires at
    /// half the weapon's ShotTime, aims 0.125 better.
    pub nightmare: bool,
    /// A scripted state looping one animation and ignoring everything (WorldReq::LoopAnim).
    pub script_loop: Option<&'static str>,
    /// Placed orders the constructor can't start (they need the order actor or the player): handed to set_orders on
    /// the first tick, as the original's FollowOrders does at PostBeginPlay.
    pub pending_orders: Option<(String, String)>,
    /// Dancing: seconds to the next chance of a turn, and a turn in progress (direction, quarter turns done).
    pub dance_timer: f32,
    pub dance_spin: Option<(f64, u8)>,
    /// A hard landing (speed down, units/s) waiting to become 'fell' damage on the next damage pass.
    pub fall_speed: Option<f64>,
    /// Walking round something it bumped into (see `steer_round`).
    pub avoid: Avoid,
    /// Wandering: the spot it's walking to (None = pick one).
    pub wander_dest: Option<DVec3>,
    /// In a conversation last frame (to notice one starting).
    pub in_con: bool,
    /// Sitting orders, up: reached the spot in front of the seat, sit this frame.
    pub reseat: bool,
    /// Dying: the body's slide with the fall (velocity, seconds left), see `death_slide`.
    pub death_slide: Option<(DVec3, f32)>,
    /// Died in water: the floating carcass (CarcassType's Mesh3) takes the body's place once it has fallen.
    pub water_carcass: Option<(String, f32)>,
    /// That floating body's entity (taken away with the body when it's picked up).
    pub float_body: Option<Entity>,
    /// Gray.Tick radiation aura (damageRadius, damageInterval, damageAmount) and its timer (damageTime).
    pub aura: Option<(f64, f32, f32)>,
    pub aura_timer: f32,
    /// MinHealth (flee at or below it; 0 = never) and FearSustainTime.
    pub min_health: f32,
    pub fear_sustain: f32,
    pub flee_dest: Option<DVec3>,
    pub flee_repick: f32,
    /// Weapons dropped (ShouldDropWeapon: an arm gone), so the body doesn't hold them too.
    pub dropped: Vec<String>,
    /// Things a script handed it since it was placed (class, count), and those it has yet to put away.
    pub given: Vec<(String, i32)>,
    pub handed: Vec<(String, i32)>,
    /// CatchFire / UpdateFire: seconds burning (None = not on fire), the 1 s damage timer, and BurnPeriod.
    pub on_fire: Option<f32>,
    pub burn_tick: f32,
    pub burn_period: f32,
    /// Barks: the state (and seek) seen last tick, to bark on changes; bPlayIdle and the Standing idle clock.
    pub bark_prev: NpcState,
    pub bark_seek: Option<(SeekKind, bool)>,
    pub play_idle: bool,
    pub idle_bark: f32,
    /// A robot's own speech sounds (it says these instead of bark conversations); None for everyone else.
    pub robot_speech: Option<Box<RobotSpeech>>,
    /// Patrolling just paused at a point: the scanning bark is due.
    pub scan_due: bool,
    /// Karkians, Greasels and Grays: their own cries instead of bark conversations.
    pub creature: Option<Creature>,
    /// EMP has started the robot sparking.
    pub sparking: bool,
    /// AvoidingProjectiles: safe where it stands but the danger isn't over - it stands and watches this spot.
    pub avoid_watch: Option<DVec3>,
    /// Seconds to the next look at the dangers while avoiding (every half second).
    pub avoid_check: f32,
    /// Shadowing: running this leg (else walking).
    pub shadow_run: bool,
    /// What an animal that eats bodies eats (its FoodClass is a body class), and its meal in progress.
    pub diet: Option<Box<Diet>>,
    pub meal: Option<Meal>,
    /// ScriptedPawn.ShadowScale (blob shadow size).
    pub shadow_scale: f32,
    /// Smarter AI (enhancement #38) state.
    pub smart: crate::smartai::SmartState,
}

pub(super) fn fv(p: &[Property], n: &str, d: f32) -> f32 {
    match find(p, n) {
        Some(Value::Float(v)) => *v,
        Some(Value::Int(v)) => *v as f32,
        Some(Value::Byte(v)) => *v as f32,
        _ => d,
    }
}

/// Enhancement "NPC Ammo Runs Out" (or DXVIEW_NPC_FINITE_AMMO=1): pawns use up ammo, reload every clip and swap
/// weapons when dry, as DeusExWeapon's script does.
pub(super) fn npc_finite_ammo() -> bool {
    static ENV: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ENV.get_or_init(|| std::env::var("DXVIEW_NPC_FINITE_AMMO").is_ok_and(|v| v == "1")) || setting!("NPCFiniteAmmo") > 0.5
}

pub(super) fn flag(p: &[Property], n: &str) -> bool {
    matches!(find(p, n), Some(Value::Bool(true)))
}

/// An actor's Tag (the class name when the map doesn't set one).
/// The actor's Tag (its class when it has none), borrowed from the level.
pub fn actor_tag(a: &dx_level::actors::ActorInfo) -> &str {
    match find(&a.props, "Tag") {
        Some(Value::Name(s)) if s != "None" && !s.is_empty() => s,
        Some(Value::Str(s)) if !s.is_empty() => s,
        _ => &a.class,
    }
}

pub(super) fn name_of(p: &[Property], n: &str) -> String {
    match find(p, n) {
        Some(Value::Name(s)) if s != "None" => s.clone(),
        // BindName and the like are strings.
        Some(Value::Str(s)) => s.clone(),
        _ => String::new(),
    }
}

impl Npc {
    /// ScriptedPawn.SetOrders(orderName, newOrderTag, bImmediate=true).
    /// uc: ScriptedPawn.SetOrders, ScriptedPawn.FindTaggedActor, ScriptedPawn.FollowOrders
    pub fn set_orders(
        &mut self,
        lvl: &dx_level::Level,
        orders: &str,
        orders_tag: &str,
        player: DVec3,
        now: f32,
    ) {
        println!(
            "ORDERS {} ({}) -> {} {} state {:?}",
            self.bind_name, lvl.actors[self.actor].class, orders, orders_tag, self.state
        );
        // Orders given while it's in a conversation wait for the conversation to end (unless it's a forced one,
        // a cut scene, which wants them at once); then the pawn follows them.
        // uc: ScriptedPawn.Conversation.SetOrders
        // uc: ScriptedPawn.Conversation.FollowOrders
        // uc: ScriptedPawn.FirstPersonConversation.SetOrders
        // uc: ScriptedPawn.FirstPersonConversation.FollowOrders
        // uc: ScriptedPawn.ResetConvOrders
        if self.in_con && !crate::consys::forced() {
            self.conv_orders = Some((orders.to_string(), orders_tag.to_string()));
            return;
        }
        // A robot knocked out by EMP takes no orders.
        // uc: Robot.SetOrders
        if self.hp_body.robot && self.emp_hp <= 0.0 {
            return;
        }
        let tagged = || {
            lvl.actors
                .iter()
                .filter(|a| name_of(&a.props, "Tag").eq_ignore_ascii_case(orders_tag))
                .map(|a| {
                    let l = a.location();
                    DVec3::new(l[0] as f64, l[1] as f64, l[2] as f64)
                })
                .min_by(|a, b| a.distance(player).total_cmp(&b.distance(player)))
        };
        match orders.to_ascii_lowercase().as_str() {
            "attacking" | "fleeing" | "alerting" | "seeking" => {
                // Hostile orders: the order tag's pawn (the player when there's none) becomes the enemy.
                if orders_tag.is_empty() {
                    self.alliances.change_ally("Player", -1.0, true, false);
                    self.reaction = 1.0;
                    self.target = Some(Target::Player);
                    self.last_seen = now;
                    self.last_pos = player;
                    self.state = NpcState::Attacking;
                    self.weapon_drawn = true;
                }
            }
            o => {
                if o == "leaving" {
                    self.disappear = true;
                }
                self.orders = match o {
                    "patrolling" => Orders::Patrolling,
                    "wandering" => Orders::Wandering,
                    "sitting" => Orders::Sitting,
                    "runningto" => Orders::RunningTo,
                    "following" => Orders::Following,
                    "goingto" => Orders::GoingTo,
                    "waitingfor" => Orders::WaitingFor,
                    "leaving" => Orders::Patrolling,
                    "dancing" => Orders::Dancing,
                    "shadowing" => Orders::Shadowing,
                    _ => Orders::Standing,
                };
                self.order_tag = orders_tag.to_string();
                // (The player's own tag - JCDenton, Player - means the player, followed where he is now.)
                let player_tag = ["JCDenton", "Player", "DeusExPlayer"].iter().any(|t| t.eq_ignore_ascii_case(orders_tag));
                self.order_goal = if orders_tag.is_empty() || player_tag {
                    None
                } else {
                    tagged()
                };
                self.backpedal = -1.0;
                self.follow_dest = None;
                self.route = None;
                self.patrol_dest = None;
                self.wander_dest = None;
                self.wander_goal = None;
                self.pause = 0.0;
                self.orders_failed = false;
                if self.orders == Orders::Standing && o != "standing" {
                    self.home = self.body.as_ref().map_or(self.home, |b| b.location);
                }
            }
        }
    }

    /// uc: ScriptedPawn.InitializePawn, ScriptedPawn.InitializeAlliances, ScriptedPawn.InitializeHomeBase, ScriptedPawn.PreBeginPlay
    pub fn new(actor: usize, blocker: usize, p: &[Property], yaw_units: i32, home: DVec3) -> Npc {
        let initial: Vec<(String, f32, bool)> = p
            .iter()
            .filter(|x| x.name == "InitialAlliances")
            .filter_map(|x| match &x.value {
                Value::Alliance(n, l, perm) if !n.is_empty() && n != "None" => {
                    Some((n.clone(), *l, *perm))
                }
                _ => None,
            })
            .collect();
        let mut alliances =
            imsim_core::alliance::AllianceTable::new(&name_of(p, "Alliance"), initial);
        alliances.max_provocations = match find(p, "MaxProvocations") {
            Some(Value::Int(n)) => *n,
            _ => 1,
        };
        alliances.sustain_time = fv(p, "AgitationSustainTime", 30.0);
        alliances.decay_rate = fv(p, "AgitationDecayRate", 0.05);
        let rot_rate = match find(p, "RotationRate") {
            Some(Value::Rotator(r)) => r[1] as f64,
            _ => 20000.0,
        };
        let mut params = MoveParams::default();
        params.radius = fv(p, "CollisionRadius", 20.0) as f64;
        params.height = fv(p, "CollisionHeight", 47.5) as f64;
        params.stop_at_ledges = true;
        params.ground_speed = fv(p, "GroundSpeed", 200.0) as f64;
        params.accel_rate = fv(p, "AccelRate", 500.0) as f64;
        params.max_step_height = fv(p, "MaxStepHeight", 25.0) as f64;

        let disappear = name_of(p, "Orders").eq_ignore_ascii_case("Leaving");
        let orders = match name_of(p, "Orders").to_ascii_lowercase().as_str() {
            "patrolling" => Orders::Patrolling,
            "wandering" => Orders::Wandering,
            "sitting" => Orders::Sitting,
            // Placed followers of the player (an OrderTag naming a pawn stays Standing for now).
            "following" if { let t = name_of(p, "OrderTag"); t.is_empty() || t.eq_ignore_ascii_case("None") || t.eq_ignore_ascii_case("JCDenton") || t.eq_ignore_ascii_case("Player") } => Orders::Following,
            // uc: ScriptedPawn.Leaving.BeginState (Leaving just goes Patrolling)
            // Leaving orders simply patrol.
            // uc: ScriptedPawn.Leaving:Begin
            "leaving" => Orders::Patrolling,
            "dancing" => Orders::Dancing,
            "shadowing" => Orders::Shadowing,
            // (Idle, Paralyzed, Stasis: Standing for now. Attacking, RunningTo, GoingTo, WaitingFor and
            // Fleeing start on the first tick: pending_orders.)
            _ => Orders::Standing,
        };
        let yaw = yaw_units as f64 / 65536.0 * std::f64::consts::TAU;
        Npc {
            rest_t: 0.0,
            rest_at: DVec3::splat(f64::NAN),
            net: None,
            net_player: None,
            net_shots: 0,
            actor,
            blocker,
            alliance: name_of(p, "Alliance"),
            alliances,
            state: NpcState::Idle,
            target: None,
            last_seen: -100.0,
            last_pos: DVec3::ZERO,
            yaw,
            body: None,
            params,
            weapon: None,
            inited: false,
            loaded: 0,
            shot_timer: 0.0,
            reload_timer: 0.0,
            sight_radius: fv(p, "SightRadius", 2500.0) as f64,
            tick_visible: !matches!(find(p, "bTickVisibleOnly"), Some(Value::Bool(false))),
            last_rendered: -1.0e9,
            start_in: 0.0,
            render_check: 0.0,
            fov_cos: (fv(p, "AIHorizontalFov", 160.0) as f64 / 2.0)
                .to_radians()
                .cos(),
            vfov_tan: (fv(p, "AIHorizontalFov", 160.0) as f64 / fv(p, "AspectRatio", 2.3).max(0.1) as f64 / 2.0)
                .clamp(1.0, 89.0)
                .to_radians()
                .tan(),
            min_ang_tan: (fv(p, "AngularResolution", 1.0).max(0.0) as f64 * 0.5).to_radians().tan(),
            base_accuracy: fv(p, "BaseAccuracy", 0.2),
            surprise: fv(p, "SurprisePeriod", 2.0),
            enemy_timeout: fv(p, "EnemyTimeout", 5.0),
            enemy_timer: 0.0,
            yaw_rate: rot_rate / 65536.0 * std::f64::consts::TAU,
            anim: "",
            think: (actor as f32 * 0.13) % 0.25,
            seed: 0x2545_F491_4F6C_DD1D ^ (actor as u64).wrapping_mul(0x9E37_79B9),
            orders,
            order_tag: name_of(p, "OrderTag"),
            order_goal: None,
            walk_frac: fv(p, "WalkingSpeed", 0.4) as f64,
            walk_anim_mult: fv(p, "walkAnimMult", 0.7),
            run_anim_mult: fv(p, "runAnimMult", 1.0),
            restlessness: fv(p, "Restlessness", 0.5),
            wanderlust: fv(p, "Wanderlust", 0.5),
            stand_height: fv(p, "CollisionHeight", 47.5) as f64,
            melee_wait: None,
            keep_drawn: matches!(find(p, "bKeepWeaponDrawn"), Some(Value::Bool(true))),
            use_fallback: matches!(find(p, "bUseFallbackWeapons"), Some(Value::Bool(true))),
            weapon_drawn: false,
            home,
            home_yaw: yaw,
            use_home: true,
            home_extent: match find(p, "HomeExtent") {
                Some(Value::Float(v)) => *v as f64,
                _ => 800.0,
            },
            defend_home: matches!(find(p, "bDefendHome"), Some(Value::Bool(true))),
            combat_anchor: None,
            animal: find(p, "FoodHealth").is_some()
                || matches!(name_of(p, "Alliance").as_str(), "Rat" | "Fly"),
            wander_goal: None,
            patrol_dest: None,
            pause: 0.0,
            pause_yaw: None,
            route: None,
            sitting: false,
            seat: None,
            orders_failed: false,
            hp_body: {
                let mut b = crate::damage::Body::new(p).animal(find(p, "FoodHealth").is_some());
                if crate::tnmmode::active() {
                    b.tnm = Some(crate::tnmpawn::TnmBody::new(p));
                }
                b
            },
            take_hit_timer: 0.0,
            knocked_out: false,
            searched: false,
            just_fired: false,
            readiness: 0.0,
            reaction: 0.0,
            sustain: 0.0,
            cycle: 0.0,
            vis_threshold: fv(p, "VisibilityThreshold", 0.01),
            hear_threshold: fv(p, "HearingThreshold", 0.15),
            sight_pct: fv(p, "SightPercentage", 0.5),
            react_presence: flag(p, "bReactPresence"),
            react_loud: flag(p, "bReactLoudNoise"),
            react_shot: flag(p, "bReactShot"),
            react_distress: flag(p, "bReactDistress"),
            react_alarm: flag(p, "bReactAlarm"),
            react_carcass: flag(p, "bReactCarcass"),
            hate_carcass: flag(p, "bHateCarcass"),
            fear_carcass: flag(p, "bFearCarcass"),
            react_projectiles: flag(p, "bReactProjectiles"),
            react_futz: flag(p, "bReactFutz"),
            hate_shot: flag(p, "bHateShot"),
            fear_shot: flag(p, "bFearShot"),
            hate_weapon: flag(p, "bHateWeapon"),
            fear_weapon: flag(p, "bFearWeapon"),
            hate_hacking: flag(p, "bHateHacking"),
            fear_hacking: flag(p, "bFearHacking"),
            fear_alarm: flag(p, "bFearAlarm"),
            fear_distress: flag(p, "bFearDistress"),
            fear_injury: flag(p, "bFearInjury"),
            fear_indirect_injury: flag(p, "bFearIndirectInjury"),
            hate_indirect_injury: flag(p, "bHateIndirectInjury"),
            melee_best: f64::MAX,
            melee_stuck: 0.0,
            fear: imsim_core::reactions::Fear::new(fv(p, "FearSustainTime", 25.0), fv(p, "FearDecayRate", 0.5)),
            futz_timer: 0.0,
            fear_flee: false,
            cower: flag(p, "bCower"),
            stim_check: 0.0,
            avoid_harm: flag(p, "bAvoidHarm"),
            raise_alarm: match find(p, "RaiseAlarm") {
                Some(Value::Byte(b)) => *b,
                _ => 2,
            },
            alarm_timer: 0.0,
            alert_pending: false,
            body_alarm: None,
            alert: None,
            carcasses_seen: Vec::new(),
            carcass_check: 0.0,
            beam_check: 0.0,
            potential_enemy: None,
            killer_alliance: String::new(),
            killer_bind: String::new(),
            killswitch: None,
            emit_carcass: false,
            avoiding: 0.0,
            can_bleed: !matches!(find(p, "bCanBleed"), Some(Value::Bool(false))),
            service_cooldown: 0.0,
            service_pause: 0.0,
            flee_big: matches!(find(p, "bFleeBigPawns"), Some(Value::Bool(true)))
                || find(p, "majorDir").is_some(),
            cleaner: find(p, "majorDir").is_some(),
            clean_time: 0.0,
            stall: 0.0,
            can_open_doors: !matches!(find(p, "bCanOpenDoors"), Some(Value::Bool(false))),
            door: None,
            stalls: 0,
            minor_dir: match find(p, "minorDir") {
                Some(Value::Byte(b)) => *b,
                _ => 0,
            },
            major_dir: match find(p, "majorDir") {
                Some(Value::Byte(b)) => *b,
                _ => 0,
            },
            startle_timer: 0.0,
            squeak_timer: 0.0,
            food_scan: 0.0,
            dog_timer: 0.0,
            disappear,
            leave_after_fleeing: matches!(find(p, "bLeaveAfterFleeing"), Some(Value::Bool(true))),
            fled: false,
            vanishing: false,
            conv_orders: None,
            no_two_handed: false,
            hostile_to_player: false,
            cower_t: 3.0,
            cower_move: None,
            cower_begun: false,
            cower_since: 0.0,
            body_damage: 0.0,
            service_shown: false,
            can_crouch: flag(p, "bCanCrouch"),
            can_strafe: flag(p, "bCanStrafe"),
            can_swim: flag(p, "bCanSwim"),
            must_face: flag(p, "bMustFaceTarget"),
            fire_angle: fv(p, "FireAngle", 360.0),
            atk_phase: AtkPhase::TurnFirst,
            atk_chase: false,
            atk_nodes: 0,
            atk_tick: 0.0,
            backpedal: -1.0,
            follow_dest: None,
            crouch_rate: fv(p, "CrouchRate", 0.25),
            crouching: false,
            crouch_timer: 0.0,
            crouch_rolled: false,
            bind_name: name_of(p, "BindName"),
            important: flag(p, "bImportant"),
            bleed_rate: 0.0,
            drop_counter: 0.0,
            clot_period: fv(p, "ClotPeriod", 30.0),
            hate_distress: flag(p, "bHateDistress"),
            hate_injury: flag(p, "bHateInjury"),
            seek: None,
            seek_level: 0,
            ammo: None,
            carried: false,
            emp_hp: fv(p, "EMPHitPoints", 0.0),
            arsenal: Vec::new(),
            ammo_left: Vec::new(),
            weapon_timer: 10.0,
            switch_check: 0.0,
            fire_timer: 0.0,
            in_fight: false,
            shots_told: 0,
            flared: false,
            swap_carcass: None,
            crazed: 0.0,
            dominated: false,
            nightmare: false,
            script_loop: None,
            pending_orders: {
                let o = name_of(p, "Orders").to_ascii_lowercase();
                let deferred = matches!(o.as_str(), "attacking" | "fleeing" | "runningto" | "goingto" | "waitingfor" | "alerting" | "seeking")
                    || (o == "following" && orders == Orders::Standing);
                deferred.then(|| (o, name_of(p, "OrderTag")))
            },
            dance_timer: 5.0,
            dance_spin: None,
            fall_speed: None,
            avoid: Avoid::default(),
            wander_dest: None,
            in_con: false,
            reseat: false,
            death_slide: None,
            water_carcass: None,
            float_body: None,
            aura: None,
            aura_timer: 0.0,
            min_health: fv(p, "MinHealth", 0.0),
            fear_sustain: fv(p, "FearSustainTime", 25.0),
            flee_dest: None,
            flee_repick: 0.0,
            dropped: Vec::new(),
            given: Vec::new(),
            handed: Vec::new(),
            on_fire: None,
            burn_tick: 0.0,
            burn_period: fv(p, "BurnPeriod", 30.0),
            bark_prev: NpcState::Idle,
            bark_seek: None,
            play_idle: flag(p, "bPlayIdle"),
            shadow_scale: fv(p, "ShadowScale", 1.0),
            idle_bark: 8.0 + crate::sound::frand() * 14.0,
            robot_speech: (fv(p, "EMPHitPoints", 0.0) > 0.0).then(|| Box::new(RobotSpeech::new(p))),
            creature: Creature::of(p),
            scan_due: false,
            sparking: false,
            avoid_watch: None,
            avoid_check: 0.0,
            shadow_run: false,
            diet: Diet::new(p),
            meal: None,
            smart: crate::smartai::SmartState::new(p),
        }
    }

    /// ScriptedPawn's Play<Mode>Sound calls (StartAIBarkConversation), from the state changes they sit on.
    /// uc: ScriptedPawn.PlayIdleSound, ScriptedPawn.PlaySurpriseSound, ScriptedPawn.PlayTargetAcquiredSound, ScriptedPawn.PlayAreaSecureSound, ScriptedPawn.PlayTargetLostSound, ScriptedPawn.PlaySearchGiveUpSound, ScriptedPawn.PlayPreAttackSearchingSound, ScriptedPawn.PlayPreAttackSightingSound, ScriptedPawn.PlayPostAttackSearchingSound, ScriptedPawn.PlayCarcassSound, ScriptedPawn.PlayGoingForAlarmSound, ScriptedPawn.PlayOutOfAmmoSound, ScriptedPawn.PlayCriticalDamageSound, ScriptedPawn.PlayOnFireSound, ScriptedPawn.PlayTearGasSound, ScriptedPawn.Standing:Fidget
    pub(super) fn barks(&mut self, dt: f32, standing_still: bool, at: Option<DVec3>) {
        use crate::consys::BarkMode as B;
        let prev = self.bark_prev;
        let now = self.state;
        let seek = self.seek.as_ref().map(|s| (s.kind, s.post_combat));
        let mut out = None;
        if std::mem::discriminant(&prev) != std::mem::discriminant(&now) {
            out = match now {
                // Surprise: only when the pause is long enough to play out ((1-ReactionLevel) x SurprisePeriod >= 0.25).
                NpcState::Surprised(w) if w >= 0.25 => Some(B::Surprise),
                // BeginAttack: PlayTargetAcquiredSound.
                NpcState::Attacking => Some(B::TargetAcquired),
                // Fleeing in fright: the Surprise label's PlaySurpriseSound; hurt or dry: CriticalDamage / OutOfAmmo.
                NpcState::Fleeing if self.fear_flee => Some(B::Surprise),
                NpcState::Fleeing => Some(if self.should_flee() { B::CriticalDamage } else { B::OutOfAmmo }),
                NpcState::Alerting => Some(B::GoingForAlarm),
                NpcState::Burning => Some(B::OnFire),
                NpcState::RubbingEyes(_) if !matches!(prev, NpcState::RubbingEyes(_)) => Some(B::TearGas),
                // Done fighting: the enemy's gone (FindBestEnemy -> AreaSecure), or the search gave up.
                NpcState::Idle => match prev {
                    NpcState::Attacking => Some(B::AreaSecure),
                    NpcState::Seeking => Some(match self.bark_seek {
                        Some((_, true)) => B::TargetLost,
                        _ => B::SearchGiveUp,
                    }),
                    _ => None,
                },
                _ => None,
            };
        }
        // Seeking.Begin: what started the search.
        if now == NpcState::Seeking && seek.is_some() && (prev != NpcState::Seeking || seek.map(|s| s.0) != self.bark_seek.map(|s| s.0)) {
            out = seek.map(|(k, post)| {
                if post {
                    B::PostAttackSearching
                } else {
                    match k {
                        SeekKind::Sound => B::PreAttackSearching,
                        SeekKind::Sight => B::PreAttackSighting,
                        SeekKind::Carcass => B::Gore,
                        SeekKind::Guess => B::PostAttackSearching,
                    }
                }
            });
        }
        // Standing: Sleep(8..22 s) and a fidget, then a 30% chance of PlayIdleSound.
        if now == NpcState::Idle && standing_still && self.play_idle {
            self.idle_bark -= dt;
            if self.idle_bark <= 0.0 {
                self.idle_bark = 8.0 + crate::sound::frand() * 14.0 + 4.0;
                if crate::sound::frand() < 0.3 {
                    out = out.or(Some(B::Idle));
                }
            }
        }
        self.bark_prev = now;
        if seek.is_some() {
            self.bark_seek = seek;
        }
        // Patrolling, pausing at a point: PlayScanningSound.
        if std::mem::take(&mut self.scan_due) {
            out = out.or(Some(B::Scanning));
        }
        if let Some(m) = out {
            match self.robot_speech.as_deref() {
                // Robots override the sound hooks with their own recorded lines, heard 2048 units away; the
                // hooks they leave empty (idle, going for the alarm) say nothing, and the rest would ask for bark
                // conversations, which no robot has.
                Some(r) => {
                    if let Some(at) = at {
                        for snd in r.for_mode(m).into_iter().flatten() {
                            crate::sound::play(snd, at, r.volume, 2048.0, 1.0);
                        }
                    }
                }
                None => match self.creature {
                    Some(c) => {
                        if let Some(at) = at {
                            if let Some(snd) = c.cry(m, self.state == NpcState::Fleeing) {
                                crate::sound::play(snd, at, 1.0, 1024.0, 1.0);
                            }
                        }
                    }
                    None => crate::consys::bark(self.blocker, m),
                },
            }
        }
    }

    /// GetPawnAllianceType == ALLIANCE_Friendly.
    pub fn friendly(&self, alliance: &str) -> bool {
        !alliance.is_empty()
            && (alliance.eq_ignore_ascii_case(&self.alliance)
                || self.alliances.friendly_to(alliance))
    }

    /// SetSeekLocation: forget the enemy and remember where to look.
    /// uc: ScriptedPawn.SetSeekLocation
    pub(super) fn set_seek_location(&mut self, pos: DVec3, kind: SeekKind, post_combat: bool) {
        self.target = None;
        let s = self.seek.get_or_insert(Seek {
            kind,
            pos,
            dest: pos,
            located: true,
            phase: SeekPhase::Begin,
            post_combat: false,
        });
        s.kind = kind;
        s.pos = pos;
        s.located = true;
        if post_combat {
            s.post_combat = true;
        }
        self.seek_level = self
            .seek_level
            // (An overhaul's perk Tactical Distraction keeps them looking for longer.)
            .max(match kind {
                SeekKind::Sight => 1,
                _ if crate::overhaul::active() && crate::perks::has("PerkTacticalDistraction") => 5,
                _ => 3,
            });
    }

    /// GotoState('Seeking'): stand up, draw the weapon, start at Begin.
    /// uc: ScriptedPawn.Seeking.BeginState, ScriptedPawn.HandlingEnemy.BeginState
    pub(super) fn enter_seeking(&mut self) {
        self.stand_up();
        self.state = NpcState::Seeking;
        self.weapon_drawn = true;
        self.route = None;
        self.pause = 0.0;
        if let Some(s) = self.seek.as_mut() {
            s.phase = SeekPhase::Begin;
        }
    }

    /// A new place to look while already seeking (Seeking.HandleSighting / HandleLoudNoise): interrupts
    /// GoToLocation/TurnToLocation; during the wait it cuts the look-around short.
    /// uc: ScriptedPawn.Seeking.HandleSighting, ScriptedPawn.Seeking.HandleLoudNoise
    pub(super) fn reseek(&mut self, pos: DVec3, kind: SeekKind) {
        self.set_seek_location(pos, kind, false);
        if let Some(s) = self.seek.as_mut() {
            s.dest = pos;
            if matches!(
                s.phase,
                SeekPhase::Go | SeekPhase::Overshoot(_) | SeekPhase::Turn
            ) {
                s.phase = SeekPhase::Go;
                self.route = None;
            }
        }
    }

    /// Leave Seeking and go back to orders (DoneSeek -> FollowOrders).
    /// uc: ScriptedPawn.Seeking:DoneSeek, ScriptedPawn.Seeking.EndState
    pub(super) fn finish_seek(&mut self) {
        if self.state == NpcState::Seeking {
            crate::smartai::search_failed(self);
        }
        self.state = NpcState::Idle;
        self.seek = None;
        self.seek_level = 0;
        self.route = None;
        self.patrol_dest = None;
        self.wander_dest = None;
        self.orders_failed = false;
    }

    /// SetEnemy + HandleEnemy: attack, after the surprise pause that ReactionLevel hasn't covered yet.
    /// HandleEnemy: HandlingEnemy -> Attacking, or fleeing for a pawn with nothing to fight with.
    /// uc: ScriptedPawn.HandleEnemy, ScriptedPawn.HandlingEnemy.BeginState
    pub(super) fn handle_enemy(&mut self, t: Target, pos: DVec3, seen_at: f32, now: f32) {
        // HandlingEnemy.BeginState: RAISEALARM_BeforeAttacking goes for the alarm whatever the pawn holds (the
        // training stealth maze's unarmed soldiers); Attacking then finds no weapon and flees.
        if self.weapon.is_some() || (self.raise_alarm == 0 && self.alarm_timer <= 0.0) {
            self.begin_attack(t, pos, seen_at);
        } else {
            self.flee_from(t, pos, now, false);
        }
    }

    /// uc: ScriptedPawn.SetEnemy, ScriptedPawn.Attacking:Surprise, ScriptedPawn.Attacking:BeginAttack
    /// SetEnemy while already fighting: a new target, just seen; the enemy timer starts again.
    pub(super) fn set_enemy(&mut self, t: Target, pos: DVec3, now: f32) {
        self.target = Some(t);
        self.last_pos = pos;
        self.last_seen = now;
        self.enemy_timer = 0.0;
        self.route = None;
    }

    pub(super) fn begin_attack(&mut self, t: Target, pos: DVec3, seen_at: f32) {
        self.target = Some(t);
        self.fear_flee = false;
        self.last_pos = pos;
        self.last_seen = seen_at;
        self.readiness = 1.0;
        self.enemy_timer = 0.0;
        if matches!(self.state, NpcState::Idle | NpcState::Seeking) {
            if matches!(t, Target::Player) {
                crate::missions::player_detected(self.actor);
                // Turned on the player by his own provocation (a friend he hurt): the "you asked for it" line.
                // uc: ScriptedPawn.PlayAllianceHostileSound
                if self.alliances.agitated() {
                    crate::consys::bark(self.blocker, crate::consys::BarkMode::AllianceHostile);
                }
            }
            self.combat_anchor = None;
            self.stand_up();
            self.seek = None;
            self.seek_level = 0;
            self.route = None;
            self.pause = 0.0;
            let wait = (1.0 - self.reaction) * self.surprise;
            self.state = if wait < 0.25 {
                NpcState::Attacking
            } else {
                NpcState::Surprised(wait)
            };
            // HandlingEnemy: RAISEALARM_BeforeAttacking runs for an alarm first (if there is one to push).
            self.alert_pending = self.raise_alarm == 0 && self.alarm_timer <= 0.0;
        }
    }

    /// uc: ScriptedPawn.StandUp
    pub(super) fn stand_up(&mut self) {
        if self.sitting {
            self.sitting = false;
            self.seat = None;
            if let Some(b) = self.body.as_mut() {
                b.physics = Physics::Falling;
            }
        }
    }

    /// GetAllianceType == ALLIANCE_Hostile.
    /// GetAllianceType with bReverseAlliances (a scrambled robot): friends are enemies and enemies friends.
    /// uc: Robot.Tick
    pub fn hates(&self, alliance: &str) -> bool {
        if self.crazed > 0.0 {
            self.alliances.friendly_to(alliance)
        } else {
            self.alliances.hostile_to(alliance)
        }
    }

    /// The ammo class a weapon would load: what the pawn was given if the weapon takes it, else its AmmoName.
    pub(super) fn ammo_class_for<'a>(&'a self, w: &'a WeaponStats) -> Option<&'a str> {
        if let Some(a) = &self.ammo {
            if w.ammo_names.iter().any(|n| n.eq_ignore_ascii_case(a))
                || w.ammo_class
                    .as_deref()
                    .is_some_and(|c| c.eq_ignore_ascii_case(a))
            {
                return Some(a.as_str());
            }
        }
        w.ammo_class.as_deref()
    }

    pub(super) fn ammo_count(&self, class: &str) -> i32 {
        self.ammo_left
            .iter()
            .find(|x| x.0.eq_ignore_ascii_case(class))
            .map(|x| x.1)
            .unwrap_or(0)
    }

    /// Rounds left for the weapon in hand (None for weapons that need none).
    pub(super) fn weapon_ammo(&self) -> Option<i32> {
        let w = self.weapon.as_ref()?;
        if w.reload_count == 0 {
            return None;
        }
        Some(
            self.ammo_class_for(w)
                .map(|a| self.ammo_count(a))
                .unwrap_or(0),
        )
    }

    pub(super) fn use_ammo(&mut self) {
        let Some(w) = self.weapon.clone() else {
            return;
        };
        if w.reload_count == 0 {
            return;
        }
        let Some(k) = self.ammo_class_for(&w).and_then(|a| self.ammo_left.iter().position(|x| x.0.eq_ignore_ascii_case(a))) else { return };
        let e = &mut self.ammo_left[k];
        e.1 = (e.1 - 1).max(0);
    }

    /// ScriptedPawn.SwitchToBestWeapon: score every usable weapon by how far the enemy is from the middle of its
    /// best range (lower is better), adjusted by its damage type against this enemy; fallback weapons (knives,
    /// crowbars) only win when nothing else has ammo (unless bUseFallbackWeapons), and a new choice is kept for a while.
    /// uc: ScriptedPawn.SwitchToBestWeapon, ScriptedPawn.GetWeaponBestRange, ScriptedPawn.WeaponDamageType
    pub(super) fn switch_to_best_weapon(&mut self, enemy: Option<EnemyInfo>) {
        let e = enemy.unwrap_or(EnemyInfo { range: 400.0, ..Default::default() });
        let enemy_set = enemy.is_some();
        let pawn = enemy_set && !e.player;
        let (min_enemy, acc_enemy) = e.wrange.map(|(a, b)| (a as f64, b as f64)).unwrap_or((0.0, 0.0));
        let mut best: Option<(usize, f64, i32)> = None;
        for i in 0..self.arsenal.len() {
            let w = &self.arsenal[i];
            let mut valid = true;
            if w.reload_count > 0 {
                valid = self
                    .ammo_class_for(w)
                    .map(|a| self.ammo_count(a) >= 1)
                    .unwrap_or(false);
            }
            if !valid {
                continue;
            }
            // GetWeaponBestRange: GetWeaponRanges (thrown: no minimum), narrowed by AIMinRange / AIMaxRange.
            let (wmin, wacc, _) = w.ranges();
            let (wmin, wacc) = (wmin as f64, wacc as f64);
            let (ai_min, ai_max) = (w.ai_min_range as f64, w.ai_max_range as f64);
            let mut min_r = if ai_min > 0.0 && ai_min >= wmin && ai_min <= wacc { ai_min } else { wmin };
            let acc_r = if ai_max > 0.0 && ai_max >= wmin && ai_max <= wacc { ai_max } else { wacc };
            if min_r > acc_r {
                min_r = acc_r;
            }
            let cutoff = min_r + self.params.radius + e.radius;
            let range = ((acc_r - min_r) * 0.5).max(50.0);
            let center = min_r + (acc_r - min_r) * 0.5;
            let mut score = (e.range - center).abs() / range;
            if min_r >= min_enemy && acc_r <= acc_enemy {
                score += 0.5;
            }
            if cutoff >= e.range - self.params.radius && cutoff >= 256.0 {
                score += 10000.0;
            }
            let mut level = 3;
            if w.fallback && !self.use_fallback {
                level = 2;
            }
            if !enemy_set && !w.use_as_drawn {
                level = 1;
            }
            if w.ai_fire_delay > 0.0 && self.fire_timer > 0.0 {
                level = 0;
            }
            // Adjust by opponent and damage type.
            let ammo = self.ammo_class_for(w);
            match w.ai_damage_type(ammo) {
                "Exploded" => score -= 0.2,
                "Stunned" => {
                    if pawn {
                        score += if e.stunned { 1000.0 } else { -1.5 };
                    }
                    if e.player {
                        score += 10.0;
                    }
                }
                "TearGas" => {
                    if (pawn && e.stunned) || e.robot {
                        valid = false;
                    } else if pawn {
                        score -= 5.0;
                    }
                }
                "HalonGas" => {
                    if (pawn && (e.stunned || e.on_fire)) || e.robot {
                        valid = false;
                    } else if pawn {
                        score -= 3.0;
                    }
                }
                "PoisonGas" | "Poison" | "PoisonEffect" | "Radiation" => {
                    if e.robot {
                        valid = false;
                    }
                }
                "Burned" | "Flamed" | "Shot" => {
                    if e.robot {
                        score += 0.5;
                    }
                }
                "Sabot" => {
                    if e.robot {
                        score -= 0.5;
                    }
                }
                "EMP" | "NanoVirus" => {
                    if e.robot {
                        score -= 5.0;
                    } else if e.player {
                        score += 5.0;
                    } else {
                        valid = false;
                    }
                }
                _ => {}
            }
            let current = self.weapon.as_ref().is_some_and(|c| c.class == w.class);
            if current && self.weapon_timer < 10.0 {
                if self.weapon_timer < 5.0 {
                    score = -10.0;
                } else {
                    score -= ((10.0 - self.weapon_timer) / 5.0) as f64;
                }
            } else {
                score = (score + self.rand() as f64 * 0.1 - 0.05).max(0.0);
            }
            if !valid {
                continue;
            }
            let win = match best {
                None => true,
                Some((_, bs, bl)) => level > bl || (level == bl && bs > score),
            };
            if win {
                best = Some((i, score, level));
            }
        }
        self.take_up(best.map(|b| b.0), enemy.is_some());
    }

    /// SwitchToBestWeapon's end: the weapon it chose comes out.
    pub(super) fn take_up(&mut self, best: Option<usize>, fighting: bool) {
        let new = best.map(|b| self.arsenal[b].clone());
        let changed =
            new.as_ref().map(|w| w.class.clone()) != self.weapon.as_ref().map(|w| w.class.clone());
        if changed {
            self.weapon_timer = if fighting { 0.0 } else { 10.0 };
            self.reload_timer = 0.0;
            self.weapon = new;
            if let Some(w) = self.weapon.clone() {
                let left = if npc_finite_ammo() { self.weapon_ammo().unwrap_or(i32::MAX) } else { i32::MAX };
                self.loaded = (w.reload_count.max(1) as i32).min(left).max(0) as u32;
                if let Some(a) = self.ammo_class_for(&w).map(str::to_owned) {
                    if w.reload_count > 0 {
                        self.ammo = Some(a);
                    }
                }
            }
        }
    }

    /// ScriptedPawn.ShouldFlee: at or below MinHealth, or any limb gone (only for pawns with a MinHealth).
    /// uc: ScriptedPawn.ShouldFlee
    /// Robots and animals only go by their health (they have no limbs to lose).
    /// uc: Robot.ShouldFlee
    /// uc: Animal.ShouldFlee
    pub(super) fn should_flee(&self) -> bool {
        let b = &self.hp_body;
        if b.robot || b.animal {
            return self.min_health > 0.0 && b.health <= self.min_health;
        }
        self.min_health > 0.0
            && (b.health <= self.min_health || b.parts[2..6].iter().any(|&h| h <= 0.0))
    }

    /// ShouldDropWeapon: an arm is gone.
    /// uc: ScriptedPawn.ShouldDropWeapon
    /// Robots and animals never drop theirs.
    /// uc: Robot.ShouldDropWeapon
    /// uc: Animal.ShouldDropWeapon
    pub(super) fn should_drop_weapon(&self) -> bool {
        let b = &self.hp_body;
        if b.robot || b.animal {
            return false;
        }
        (b.parts[2] <= 0.0 || b.parts[3] <= 0.0) && b.health > 0.0
    }

    /// SetReactions for the state this pawn is in (ScriptedPawn BeginState / EndState calls): the orders states
    /// (Standing, Patrolling, Wandering, Sitting, ...) react to everything, Seeking ignores alarms and bodies,
    /// AvoidingProjectiles ignores projectiles, a conversation blocks everything, and the busy states (Attacking,
    /// Fleeing, Alerting, Burning, TakingHit, Stunned, RubbingEyes, the surprise before HandlingEnemy) only notice
    /// being hurt.
    /// uc: ScriptedPawn.SetReactions, ScriptedPawn.BlockReactions, ScriptedPawn.ResetReactions, ScriptedPawn.UpdateReactionCallbacks
    pub fn looking_for(&self, conversing: bool, first_person: bool) -> imsim_core::reactions::LookingFor {
        use imsim_core::reactions::LookingFor as L;
        if conversing {
            return if first_person { L::FIRST_PERSON_CONVERSATION } else { L::blocked(true) };
        }
        match self.state {
            NpcState::Idle if self.avoiding > 0.0 => L::AVOIDING_PROJECTILES,
            NpcState::Idle => L::ALL,
            NpcState::Seeking => L::SEEKING,
            NpcState::Dead => L::blocked(true),
            _ => L::blocked(false),
        }
    }

    /// SetEnemy(pawn, , true) + GotoState('Fleeing'): run from `t`; `fear` when it's fright rather than harm (the
    /// flight then ends once no longer fearful, hostile or not).
    /// uc: ScriptedPawn.Fleeing.BeginState
    pub(super) fn flee_from(&mut self, t: Target, pos: DVec3, now: f32, fear: bool) {
        self.stand_up();
        self.target = Some(t);
        self.last_pos = pos;
        self.last_seen = now;
        self.fear_flee = fear;
        if self.state != NpcState::Fleeing {
            self.enter_fleeing();
        }
    }

    /// ReactToFutz: a futz bark, at most every 2 s, not while distressed.
    /// uc: ScriptedPawn.ReactToFutz, ScriptedPawn.PlayFutzSound
    pub(super) fn react_to_futz(&mut self) {
        if self.react_futz && self.futz_timer <= 0.0 && !matches!(self.state, NpcState::Fleeing | NpcState::Attacking) {
            self.futz_timer = 2.0;
            crate::consys::bark(self.blocker, crate::consys::BarkMode::Futz);
        }
    }

    /// uc: ScriptedPawn.Fleeing.BeginState, ScriptedPawn.Fleeing:Begin
    pub(super) fn enter_fleeing(&mut self) {
        self.state = NpcState::Fleeing;
        self.route = None;
        self.flee_dest = None;
        self.flee_repick = 0.0;
        self.weapon_drawn = false;
        self.seek = None;
    }

    /// Anna and the MJ12 commandos never use the two-handed poses (their meshes have none).
    /// uc: ScriptedPawn.HasTwoHandedWeapon
    /// uc: AnnaNavarre.HasTwoHandedWeapon
    /// uc: MJ12Commando.HasTwoHandedWeapon
    pub(super) fn two_handed(&self) -> bool {
        !self.no_two_handed
            && self.weapon_drawn
            && self
                .weapon
                .as_ref()
                .map(|w| w.mass >= 30.0)
                .unwrap_or(false)
    }

    pub(super) fn rand(&mut self) -> f32 {
        self.seed = self
            .seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((self.seed >> 33) as f32) / (1u64 << 31) as f32
    }
}

/// Give every pawn an `Npc` brain (run once after spawning).
/// uc: ScriptedPawn.PostBeginPlay, ScriptedPawn.StartUp:Begin
pub fn attach_npcs(
    mut commands: Commands,
    level: Res<LevelRes>,
    mut blockers: ResMut<Blockers>,
    q: Query<(Entity, &Deco), Without<Npc>>,
    mut map_gen: Local<u64>,
    mut done: Local<bool>,
) {
    let _prof = crate::prof::scope("ai::attach_npcs");
    // A new map (loader.rs): start this system's per-map state over.
    if crate::loader::new_map(&mut map_gen) {
        *done = false;
    }
    if *done {
        return;
    }
    *done = true;
    for (e, d) in &q {
        // Bodies placed in the map (TerroristCarcass etc.) are already dead pawns with InitialInventory to search.
        let ma = &level.0.mesh_actors[d.mesh_actor];
        let ca = &level.0.actors[ma.actor];
        if ca.class.ends_with("Carcass") {
            let mut n = Npc::new(
                ma.actor,
                d.blocker.unwrap_or(usize::MAX),
                &ca.props,
                d.rotation[1],
                d.body.location,
            );
            n.state = NpcState::Dead;
            n.inited = true;
            commands.entity(e).insert(n);
            continue;
        }
        let Some(b) = d.blocker else { continue };
        let ai = blockers.list[b].actor;
        let a = &level.0.actors[ai];
        if find(&a.props, "GroundSpeed").is_none() {
            continue;
        }
        commands
            .entity(e)
            .insert(Npc::new(ai, b, &a.props, d.rotation[1], d.body.location));
        // bInWorld=False: placed but out of the world until a script calls EnterWorld.
        if matches!(find(&a.props, "bInWorld"), Some(Value::Bool(false))) {
            let c = &mut blockers.list[b];
            commands.entity(e).insert((
                OutOfWorld {
                    radius: fv(&a.props, "CollisionRadius", c.radius as f32) as f64,
                    height: c.height,
                },
                Visibility::Hidden,
            ));
            c.radius = 0.0;
        }
    }
}

#[cfg(test)]
mod weapon_choice_tests {
    use super::*;

    fn stats(class: &str, reload: u32, acc: f32, melee: bool, ammo: Option<&str>) -> std::sync::Arc<WeaponStats> {
        let mut p = vec![
            Property {
                name: "PlayerViewMesh".into(),
                index: 0,
                value: Value::Path("X.Y".into()),
            },
            Property {
                name: "ReloadCount".into(),
                index: 0,
                value: Value::Int(reload as i32),
            },
            Property {
                name: "AccurateRange".into(),
                index: 0,
                value: Value::Int(acc as i32),
            },
            Property {
                name: "maxRange".into(),
                index: 0,
                value: Value::Int(acc as i32 * 2),
            },
            Property {
                name: "bInstantHit".into(),
                index: 0,
                value: Value::Bool(true),
            },
        ];
        if melee {
            p.push(Property {
                name: "bHandToHand".into(),
                index: 0,
                value: Value::Bool(true),
            });
            p.push(Property {
                name: "bFallbackWeapon".into(),
                index: 0,
                value: Value::Bool(true),
            });
        }
        if let Some(a) = ammo {
            p.push(Property {
                name: "AmmoName".into(),
                index: 0,
                value: Value::Path(format!("DeusEx.{a}")),
            });
        }
        std::sync::Arc::new(weapon_stats(class, &p).unwrap())
    }

    #[test]
    fn knife_only_when_the_gun_is_empty() {
        let mut n = Npc::new(0, 0, &[], 0, DVec3::ZERO);
        n.arsenal = vec![
            stats("WeaponPistol", 6, 2400.0, false, Some("Ammo10mm")),
            stats("WeaponCombatKnife", 0, 80.0, true, None),
        ];
        n.ammo = Some("Ammo10mm".into());
        n.ammo_left = vec![("Ammo10mm".into(), 2)];
        // Even point blank, the gun beats the fallback knife while it has ammo.
        n.switch_to_best_weapon(Some(EnemyInfo { range: 40.0, radius: 16.0, player: true, ..Default::default() }));
        assert_eq!(n.weapon.as_ref().unwrap().class, "WeaponPistol");
        n.use_ammo();
        n.use_ammo();
        assert_eq!(n.weapon_ammo(), Some(0));
        n.switch_to_best_weapon(Some(EnemyInfo { range: 40.0, radius: 16.0, player: true, ..Default::default() }));
        assert_eq!(n.weapon.as_ref().unwrap().class, "WeaponCombatKnife");
    }

    #[test]
    fn use_fallback_weapons_prefers_the_knife_up_close() {
        let mut n = Npc::new(0, 0, &[], 0, DVec3::ZERO);
        n.use_fallback = true;
        n.arsenal = vec![
            stats("WeaponPistol", 6, 2400.0, false, Some("Ammo10mm")),
            stats("WeaponCombatKnife", 0, 80.0, true, None),
        ];
        n.ammo_left = vec![("Ammo10mm".into(), 20)];
        n.switch_to_best_weapon(Some(EnemyInfo { range: 40.0, radius: 16.0, player: true, ..Default::default() }));
        assert_eq!(n.weapon.as_ref().unwrap().class, "WeaponCombatKnife");
    }

    #[test]
    fn karkian_rams_then_bites_while_fire_timer_runs() {
        let mut n = Npc::new(0, 0, &[], 0, DVec3::ZERO);
        let mut bump = (*stats("WeaponKarkianBump", 0, 80.0, true, None)).clone();
        bump.fallback = false;
        bump.ai_fire_delay = 8.0;
        let mut bite = (*stats("WeaponKarkianBite", 0, 120.0, true, None)).clone();
        bite.fallback = false;
        n.arsenal = vec![bite.into(), bump.into()];
        n.weapon_timer = 100.0;
        n.fire_timer = 8.0;
        n.switch_to_best_weapon(Some(EnemyInfo { range: 60.0, radius: 16.0, player: true, ..Default::default() }));
        assert_eq!(n.weapon.as_ref().unwrap().class, "WeaponKarkianBite");
    }

    #[test]
    fn spawned_hostile_animals_hate_the_player() {
        for c in ["Doberman", "Greasel", "Karkian", "KarkianBaby", "Gray"] {
            let p = crate::spawn::hostile_animal_alliance(c).unwrap();
            let n = Npc::new(
                0,
                0,
                &[
                    p,
                    Property {
                        name: "Alliance".into(),
                        index: 0,
                        value: Value::Name(c.into()),
                    },
                ],
                0,
                DVec3::ZERO,
            );
            assert!(n.hates("Player"), "{c}");
        }
        for c in ["Mutt", "Cat", "Rat"] {
            assert!(crate::spawn::hostile_animal_alliance(c).is_none());
        }
    }
}
