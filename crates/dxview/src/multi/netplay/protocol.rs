//! What the copies of the game say to each other.

use super::*;

/// The game messages' version (Hello / Welcome).
pub const PROTO: u32 = 7;

/// Seconds before a dead player gets up again near the host (Easy / Medium).
pub const RESPAWN_SECS: f32 = 4.0;

/// Hard and Realistic co-op: the wait is longer, and if every player is down at once the level restarts for all.
pub const RESPAWN_HARD_SECS: f32 = 10.0;

/// Seconds between "everyone is down" and the host reloading the map.
pub(super) const RESET_DELAY: f32 = 3.0;

pub(super) const ME_HZ: f32 = 30.0;

pub(super) const PAWN_HZ: f32 = 15.0;

pub(super) const MOVER_HZ: f32 = 10.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Role {
    Off,
    Host,
    Client,
}

/// The host room's rules, as every player gets them.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Rules {
    pub coop: bool,
    /// Classic look for everyone (else Modern).
    pub classic: bool,
    /// Enemies tougher with more players.
    pub tough: bool,
    pub friendly_fire: bool,
    pub max_players: u8,
    /// The host's CombatDifficulty (Hard and up: a death loses the inventory).
    pub difficulty: f32,
    /// Deathmatch / Team Deathmatch: the match's rules (deathmatch.rs); None = co-op.
    pub dm: Option<crate::deathmatch::DmRules>,
}

impl Default for Rules {
    fn default() -> Self {
        Rules { coop: true, classic: false, tough: false, friendly_fire: false, max_players: 4, difficulty: 1.5, dm: None }
    }
}

/// How a player looks to the others.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Look {
    pub name: String,
    pub female: bool,
    pub skin: u8,
    /// The Augmentique outfit he wears, resolved (mesh, Texture, MultiSkins): his body is dressed in it.
    pub outfit: Option<(String, String, [String; 8])>,
    /// His weapon skins (class, Augmentique skin id): his body's weapon wears them.
    pub skins: Vec<(String, String)>,
    /// Classic: the multiplayer class he plays (MPNSF / MPUnatco / MPMJ12; None = JC Denton).
    #[serde(default)]
    pub mp_class: Option<String>,
    /// Modern cosmetics (cards.rs): his name tag's colour and his calling card ("" = none).
    #[serde(default)]
    pub tag: Option<[u8; 3]>,
    #[serde(default)]
    pub card: String,
    /// His loadout's class has quiet feet (Infiltrator): rivals' sound radar doesn't hear his steps.
    #[serde(default)]
    pub quiet: bool,
    /// Modern: the guard's uniform he wears (uniforms.rs; the guard's class): his body is dressed as that guard.
    #[serde(default)]
    pub uniform: Option<String>,
}

/// One player's body, 30 times a second.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct PState {
    /// Collision centre (Unreal units).
    pub pos: [f32; 3],
    pub vel: [f32; 3],
    /// View yaw / pitch (radians, Unreal axes: yaw from +X toward +Y).
    pub yaw: f32,
    pub pitch: f32,
    pub crouch: bool,
    pub swim: bool,
    pub dead: bool,
    /// Overall health, percent.
    pub health: u8,
    /// Weapon class in hand ("" = none).
    pub weapon: String,
    /// Shots fired so far (wrapping): a new value plays the weapon's fire sound on the others' side.
    pub shots: u8,
    /// The map this state is on (hash of its name): states from another map are ignored.
    pub map: u32,
    /// The flashlight augmentation is on.
    pub flash: bool,
    /// Augmentations running (shown as their glow on this player's body for the others).
    pub augs: Vec<String>,
    /// How much light falls on him (stealth::PlayerLight.brightness), and thermoptic camo: the host's pawns see
    /// his body by the same rules as the host's own JC.
    pub light: f32,
    pub camo: bool,
    /// The loader generation of his map: a new value is a new arrival (a reload of the same map counts).
    pub gen: u32,
    /// Looking through a scope (Classic: the sniper rifle hits hard only zoomed).
    pub scoped: bool,
    /// The mods on the weapon in hand that show on it (attach.rs: 1 silencer, 2 laser, 4 scope, 8 laser on).
    pub wmods: u8,
    /// Down (downed.rs): on the floor, alive.
    pub down: bool,
}

/// The augmentations whose glow shows on a body.
pub(super) const SHOWN_AUGS: [&str; 19] = [
    "AugVision", "AugTarget", "AugLight", "AugDrone", "AugSpeed", "AugStealth", "AugMuscle", "AugCombat", "AugBallistic",
    "AugEMP", "AugShield", "AugEnviro", "AugHealing", "AugDefense", "AugCloak", "AugRadarTrans", "AugPower", "AugAqualung",
    "AugHeartLung",
];

/// A pawn as the host sends it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct PawnNet {
    pub actor: u32,
    pub pos: [f32; 3],
    pub yaw: f32,
    pub anim: String,
    pub t: f32,
    pub rate: f32,
    pub looping: bool,
    /// 0 alive, 1 dead, 2 knocked out.
    pub dead: u8,
    pub out_of_world: bool,
    /// Destroyed on the host (gibbed, Destroy()): gone for good.
    pub gone: bool,
    pub weapon: String,
    pub shots: u8,
    /// Not drawn on the host (a body somebody carries, gibbed, swapped for its carcass).
    pub hidden: bool,
}

/// A mover as the host sends it (when it changes).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct MoverNet {
    pub idx: u16,
    pub loc: [f32; 3],
    pub rot: [i32; 3],
    pub key: u8,
    pub prev: u8,
    pub interp: bool,
    pub alpha: f32,
    pub rate: f32,
    pub old_pos: [f32; 3],
    pub old_rot: [i32; 3],
    pub opening: bool,
    pub locked: bool,
    pub destroyed: bool,
    /// TriggerOpenTimed's stay-open time left (negative = none).
    pub close: f32,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub enum HitOn {
    /// A placed pawn (actor index).
    Pawn(u32),
    /// Another player's body.
    Player(u8),
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub(super) enum Msg {
    /// `mods`: the mods this player runs (unreal_pkg::mods ids): a room's players all run the same ones.
    Hello { proto: u32, look: Look, version: String, mods: Vec<String> },
    /// Host -> a joiner who said hello: his player id.
    YouAre(u8),
    /// A joiner is ready (or not) to start.
    Ready(bool),
    /// A line typed in chat (host -> everyone: `from` = who said it).
    Chat { from: u8, text: String },
    Welcome { you: u8, map: String, rules: Rules },
    Refuse(String),
    /// Every player (the host is 0) and whether he's ready.
    Roster(Vec<(u8, Look, bool)>),
    Me(PState),
    Players(Vec<(u8, PState)>),
    Pawns(Vec<PawnNet>),
    Movers(Vec<MoverNet>),
    Flags(imsim_core::flags::FlagBase),
    Event(String, bool),
    FrobMover(u16),
    FrobFixture(u32),
    Lock(u16, bool),
    Hit { on: HitOn, damage: f32, kind: String, at: [f32; 3], from: [f32; 3] },
    /// `by`: the player who did it (friendly fire / deathmatch), None = a pawn.
    /// `at`: where it hit, from the body's centre (None: unknown); `weapon`: the attacker's weapon class.
    Damage { damage: f32, kind: String, from: [f32; 3], by: Option<u8>, at: Option<[f32; 3]>, weapon: String, scoped: bool },
    /// A player went down (`by`: the player who did it).
    Died { by: Option<u8>, kind: String },
    Travel(String),
    Speech { at: Option<[f32; 3]>, sound: String, name: String, text: String, radius: f32 },
    Noise { at: [f32; 3], radius: f32 },
    Rules(Rules),
    /// The host's goals (persona Goals screen), whenever they change.
    Goals(Vec<crate::consys::Goal>),
    /// A line for everyone's log ("X joined").
    Note(String),
    /// Host -> all: placed decorations that moved, and ones that broke, on map `map`.
    Decos { map: u32, moved: Vec<DecoNet>, gone: Vec<u32> },
    /// Joiner -> host: a decoration he pushed / carried / threw.
    DecoMove(u32, DecoNet),
    /// Joiner -> host: his shot / blow on a placed decoration.
    DecoHit { actor: u32, damage: f32, kind: String },
    /// Host -> all: an item dropped in the world (`id` > 0); joiner -> host: an item he dropped (id 0).
    ItemSpawn(u32, ItemNet),
    /// Joiner -> host: he picks the item up. Host -> the taker: it's his (the item as it was).
    ItemTake(u32),
    ItemGranted(ItemNet),
    /// Host -> all: the item is gone (somebody took it).
    ItemGone(u32),
    /// Joiner -> host: he searches the body of placed pawn `actor`. Host -> him: what he found.
    Search(u32),
    Loot { actor: u32, items: Vec<(String, i32)>, key: Option<(String, String)> },
    /// Host -> all: the laser tripwires / beams whose beam is on (placed actors), on map `map`.
    Lasers(u32, Vec<u32>),
    /// A projectile somebody launched (rocket, dart, plasma...): everyone else sees it fly (it does no harm there).
    Ghost(GhostNet),
    /// A player used one of his medkits on player `to`: `amount` health points, given on `to`'s side (the host
    /// passes it on). `by`: the healer's name.
    Heal { to: u8, amount: f32, by: String },
    // --- Protocol 2 (added at the end: nothing above shifts) ---
    /// Host -> all: placed pawn `actor` was just killed or knocked out by this hit (the joiners' copies fall the
    /// same way: ragdoll push, death side).
    PawnDied { actor: u32, hit: [f32; 3], from: [f32; 3], damage: f32, vel: [f32; 3] },
    /// Host -> all: placed pawn `actor` was blown apart (robots explode: `boom` = the blast radius, 0 = none).
    PawnGib { actor: u32, at: [f32; 3], r: f32, h: f32, robot: bool, boom: f32 },
    /// Host -> all: every player is down on Hard / Realistic - the map restarts (the host's Travel that follows
    /// reloads it; joiners come back with what their character had at its last save).
    Reset(String),
    /// Joiner -> host: he threw (or placed on a wall, `wall` = the wall's normal) a grenade: the host's to run.
    GrenThrow { class: String, pos: [f32; 3], dir: [f32; 3], wall: Option<[f32; 3]> },
    /// Host -> all: a grenade the host runs came into the world (thrown, placed on a wall).
    GrenSpawn(GrenNet),
    /// Host -> all: grenades whose state changed (where, armed, disarmed, about to go), on map `map`.
    GrenStates(u32, Vec<GrenState>),
    /// Host -> all: grenade `id` is gone - exploded (the joiners draw the blast) or picked up.
    GrenGone { map: u32, id: u32, exploded: bool },
    /// Joiner -> host: he used (disarmed / picked up) grenade `id`.
    GrenFrob(u32),
    /// Joiner -> host: a blast of his own (rocket, prod...): grenades, cameras, turrets and lasers on the host feel it.
    Blast { at: [f32; 3], radius: f32, damage: f32, kind: String },
    /// Host -> all: security cameras and turrets as the host runs them, on map `map`.
    Security(u32, SecNet),
    /// Joiner -> host: a security computer's setting (0 camera on/off: a = 1/0; 1 camera pan: a, b = pitch, yaw;
    /// 2 turret mode: a = mode), by device tag.
    SecControl { kind: u8, tag: String, a: f32, b: f32 },
    /// Joiner -> host: his shot / blow on the turret gun of placed AutoTurret `base`.
    TurretHit { base: u32, damage: f32, kind: String },
    /// Host -> all: the alarm units sounding (placed actors), on map `map`.
    Alarms(u32, Vec<u32>),
    /// Host -> all: hackable devices' strength left (placed actors), on map `map`.
    Hacks(u32, Vec<(u32, f32)>),
    /// Joiner -> host: his multitool work on placed device `actor`: strength left.
    HackSet(u32, f32),
    /// Joiner -> host: HackAction on placed device `actor` (0 camera / turret switch, 1 alarm unit silenced).
    HackAct(u32, u8),
    /// Joiner -> host: his look changed (a deathmatch character chosen after joining).
    LookIs(Look),
    /// Host -> all: the scoreboard / match state (deathmatch.rs Board).
    Board(crate::deathmatch::Board),
    /// Host -> a killer: his kill counted with this weapon class (skin unlocks, Reward).
    Frag(String),
    /// Joiner -> host: he takes a placed deathmatch pickup. Host -> him: it's his.
    PickupAsk(u32),
    PickupGrant(u32),
    /// Host -> all: the placed deathmatch pickups that are there (map hash, actors).
    Pickups(u32, Vec<u32>),
    /// Host -> all (Modern living level): every player's heat level (id, 1 suspicious / 2 wanted).
    Heat(Vec<(u8, u8)>),
    /// Host -> all: an alarm's ping (where `who` was seen), for everyone or one team.
    Ping { at: [f32; 3], who: u8, secs: f32, team: Option<u8> },
    /// Joiner -> host: his Marksman's Spotter marked a rival (the host pings it for the joiner's team).
    Spot { at: [f32; 3], who: u8 },
    /// Host -> a player: credits for something the host saw him do ("assist").
    Credit(String),
    /// Player -> host: I went down (downed.rs), last hurt by `by`.
    Downed { by: Option<u8> },
    /// A teammate's medkit on a downed player (routed by the host).
    Revive { to: u8, by: String },
    /// A line for one player only (routed by the host).
    Tell { to: u8, text: String },
    /// Modern Phase 3 mechanics (mech.rs): uniforms, Overwatch, lockdowns, killphrases.
    Mech(crate::mech::MechMsg),
}

/// A grenade the host runs, as it comes into the world.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct GrenNet {
    pub map: u32,
    pub id: u32,
    pub class: String,
    pub pos: [f32; 3],
    pub vel: [f32; 3],
    pub wall: Option<[f32; 3]>,
    pub fuse: f32,
    pub blast: f32,
}

/// A grenade's state (GS_* flags).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct GrenState {
    pub id: u32,
    pub pos: [f32; 3],
    pub vel: [f32; 3],
    pub rot: [i32; 3],
    pub flags: u8,
}

pub const GS_STUCK: u8 = 1;

pub const GS_ARMED: u8 = 2;

pub const GS_DISABLED: u8 = 4;

pub const GS_TICKING: u8 = 8;

/// Ids of grenades made while playing start here (below: placed grenades, by actor index + 1).
pub const GREN_RUNTIME: u32 = 0x4000_0000;

/// The security devices as the host runs them.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct SecNet {
    pub cams: Vec<CamNet>,
    pub turrets: Vec<TurretNet>,
}

/// A security camera: rotation (pitch, yaw), lens (LENS_*), CAM_* flags.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct CamNet {
    pub actor: u32,
    pub rot: [i32; 2],
    pub lens: u8,
    pub flags: u8,
}

/// A turret (by its placed AutoTurret base): gun rotation, lens, TUR_* flags, shots fired (wrapping).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct TurretNet {
    pub actor: u32,
    pub rot: [i32; 2],
    pub lens: u8,
    pub flags: u8,
    pub shots: u8,
}

pub const LENS_NONE: u8 = 0;

pub const LENS_BLACK: u8 = 1;

pub const LENS_GREEN: u8 = 2;

pub const LENS_RED: u8 = 3;

pub const LENS_YELLOW: u8 = 4;

pub const CAM_GONE: u8 = 1;

pub const CAM_ACTIVE: u8 = 2;

pub const CAM_TRIGGERED: u8 = 4;

pub const CAM_CONFUSED: u8 = 8;

pub const CAM_HUM: u8 = 16;

pub const TUR_GONE: u8 = 1;

pub const TUR_ACTIVE: u8 = 2;

pub const TUR_DISABLED: u8 = 4;

pub const TUR_FIRING: u8 = 8;

pub const TUR_HUM: u8 = 16;

pub const TUR_PLAYERS: u8 = 32;

pub const TUR_PAWNS: u8 = 64;

pub const TUR_CONFUSED: u8 = 128;

/// What the host said about a placed pawn's end (joiner side, read by ai::puppet_step).
#[derive(Clone, Debug)]
pub enum PawnFx {
    Died { hit: DVec3, from: DVec3, damage: f32, vel: DVec3 },
    Gibbed { at: DVec3, r: f64, h: f64, robot: bool, boom: f64 },
}

/// A placed decoration's place (Unreal units) and rotation.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct DecoNet {
    pub actor: u32,
    pub pos: [f32; 3],
    pub rot: [i32; 3],
}

/// A property value an item carries over its class defaults (a canister's AddAugs, a weapon's ammo...).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub enum NetVal {
    Int(i32),
    Float(f32),
    Bool(bool),
    Name(String),
    Str(String),
    Path(String),
}

/// An item dropped in the world: class, where it starts, how it's thrown, rounds for a weapon, overrides.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct ItemNet {
    pub map: u32,
    pub class: String,
    pub pos: [f32; 3],
    pub vel: [f32; 3],
    pub ammo: Option<i32>,
    pub extra: Vec<(String, u32, NetVal)>,
}

/// A projectile's launch, for the others to see.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct GhostNet {
    pub map: u32,
    pub class: String,
    pub pos: [f32; 3],
    pub dir: [f32; 3],
    pub speed: Option<f32>,
}

pub(super) fn encode(m: &Msg) -> Vec<u8> {
    use bincode::Options;
    bincode::DefaultOptions::new().serialize(m).unwrap_or_default()
}

pub(super) fn decode(b: &[u8]) -> Option<Msg> {
    use bincode::Options;
    bincode::DefaultOptions::new().with_limit(game::MAX_MESSAGE as u64).deserialize(b).ok()
}
