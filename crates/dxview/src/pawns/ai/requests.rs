//! What scripts and triggers ask of pawns: enter the world, leave it, go there, fall down dead.

use super::*;

/// A pawn that has left the world (ScriptedPawn.LeaveWorld): hidden, no collision, no AI.
#[derive(Component)]
pub struct OutOfWorld {
    pub radius: f64,
    pub height: f64,
}

/// Which pawns a mission script means.
#[derive(Debug, Clone)]
pub enum Sel {
    Bind(String),
    Class(String),
    /// Of a class, except one BindName.
    ClassBut(String, String),
    /// Of a class with this Tag (foreach AllActors(class, P, tag)).
    ClassTag(String, String),
    /// Mission scripts: class by IsA (subclasses too), Tag, BindName - each optional.
    Pick { class: Option<String>, tag: Option<String>, bind: Option<String> },
    /// One pawn (Level::actors index).
    Actor(usize),
}

impl Sel {
    pub fn isa(class: &str) -> Sel {
        Sel::Pick { class: Some(class.into()), tag: None, bind: None }
    }
    pub fn isa_tag(class: &str, tag: &str) -> Sel {
        Sel::Pick { class: Some(class.into()), tag: Some(tag.into()), bind: None }
    }
    pub fn tag(tag: &str) -> Sel {
        Sel::Pick { class: None, tag: Some(tag.into()), bind: None }
    }
    pub fn isa_bind(class: &str, bind: &str) -> Sel {
        Sel::Pick { class: Some(class.into()), tag: None, bind: Some(bind.into()) }
    }
}

/// Script requests on pawns (MissionScript: EnterWorld, Destroy, a fatal TakeDamage, SetLocation).
#[derive(Debug, Clone)]
pub enum WorldReq {
    Enter(Sel),
    /// A Leaving pawn nobody has seen for a while: gone (by blocker).
    Vanish(usize),
    Destroy(Sel),
    Kill(Sel),
    /// Location, yaw (Unreal units): SetLocation, SetRotation, SetOrders('Standing'), SetHomeBase.
    Teleport(Sel, DVec3, i32),
    /// ScriptedPawn.LeaveWorld: hidden, no collision, no AI until EnterWorld.
    Leave(Sel),
    /// Mission00: HealthTorso = 0, bStunned, TakeDamage(1, 'KnockedOut') - unconscious on the floor.
    KnockOut(Sel),
    /// bInvincible on / off.
    Invincible(Sel, bool),
    /// The Nameless Mod's invaders (Orders 'Shadowing'): an idle pawn goes looking where the player is.
    Hunt(Sel, DVec3),
    /// MinHealth (when it flees).
    MinHealth(Sel, f32),
    /// SetHomeBase(Location, Rotation): home where it stands now.
    HomeHere(Sel),
    /// SetHomeBase(point): home at a spot (Unreal location, yaw).
    HomeAt(Sel, DVec3, i32),
    /// HealthTorso = 0, Health = 0, TakeDamage(1, self, 'Shot'): dies with what it carries.
    KillShot(Sel),
    /// GuntherHermann state KillswitchActivated: convulses, then explodes.
    /// uc: GuntherHermann.KillswitchActivated.BeginState
    /// uc: GuntherHermann.KillswitchActivated:Begin
    Killswitch(Sel),
    /// DesiredRotation = Rotator(spot - Location).
    Face(Sel, DVec3),
    /// Mission06 TeleportPawn: SetLocation + SetRotation + SetOrders(orders).
    TeleportOrders(Sel, DVec3, i32, String),
    /// ScriptedPawn.CatchFire (The Nameless Mod's scripts).
    Ignite(Sel),
    /// Robots shut down (EMPHitPoints 0, state Disabled): The Nameless Mod's BotDisablerTrigger.
    Disable(Sel),
    /// A new BindName (and the conversations that go with it): The Nameless Mod's TNMBindNameTrigger, only for
    /// pawns whose BindName is the second value when it's set.
    Rebind(Sel, String, Option<String>),
    /// Each body part at least this much, as the scripts list them (head, torso, left leg, right leg, left arm,
    /// right arm); GenerateTotalHealth after.
    MinParts(Sel, [f32; 6]),
    /// A number of the pawn's own that a mod's script changed: GroundSpeed, SightRadius, HearingThreshold, BaseAccuracy.
    Number(Sel, &'static str, f32),
    /// A script hands it something (class, how many).
    Give(Sel, String, i32),
    /// The health it has now is what it has when whole.
    Whole(Sel),
    /// One body part's health (P_*) set by a mod's script.
    Part(Sel, usize, f32),
    /// ScriptedPawn.SetAlliance: whose side it is on.
    Side(Sel, String),
    /// A scripted state that only loops one animation and ignores everything (The Nameless Mod's
    /// ScaraKing.ScaraBan: LoopAnim('Shocked')).
    LoopAnim(Sel, &'static str),
}

pub(super) static WORLD: std::sync::Mutex<Vec<WorldReq>> = std::sync::Mutex::new(Vec::new());

/// The placed actor (index + 1, 0 = none) whose shot last hit the player: Level.Game's PlayerKiller for the mission
/// scripts (The Nameless Mod's capture in the ABI ruins).
pub(super) static LAST_PLAYER_HITTER: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

pub fn last_player_hitter() -> Option<usize> {
    LAST_PLAYER_HITTER.load(std::sync::atomic::Ordering::Relaxed).checked_sub(1)
}

pub fn clear_player_hitter() {
    LAST_PLAYER_HITTER.store(0, std::sync::atomic::Ordering::Relaxed);
}

/// Seats already taken by sitting pawns (Sitting.SitPosition).
pub(super) static TAKEN: std::sync::Mutex<Vec<usize>> = std::sync::Mutex::new(Vec::new());

pub fn world_req(r: WorldReq) {
    if env_on!("DXVIEW_WORLDLOG") {
        println!("WORLDREQ {r:?}");
    }
    if let Ok(mut q) = WORLD.lock() {
        q.push(r);
    }
}

pub(super) fn sel_matches_tag(sel: &Sel, class: &str, bind: &str, tag: &str, actor: usize) -> bool {
    match sel {
        Sel::Actor(a) => *a == actor,
        Sel::ClassTag(c, t) => class.eq_ignore_ascii_case(c) && tag.eq_ignore_ascii_case(t),
        Sel::Bind(b) => bind.eq_ignore_ascii_case(b),
        Sel::Class(c) => class.eq_ignore_ascii_case(c),
        Sel::ClassBut(c, b) => class.eq_ignore_ascii_case(c) && !bind.eq_ignore_ascii_case(b),
        Sel::Pick { class: c, tag: t, bind: b } => {
            c.as_ref().is_none_or(|c| crate::classtree::is_a(class, c))
                && t.as_ref().is_none_or(|t| t.eq_ignore_ascii_case(tag))
                && b.as_ref().is_none_or(|b| b.eq_ignore_ascii_case(bind))
        }
    }
}

/// For the PawnOrder pass (ai::npc_system): does this pawn match a selection?
pub fn sel_hit(sel: &Sel, class: &str, bind: &str, tag: &str, actor: usize) -> bool {
    sel_matches_tag(sel, class, bind, tag, actor)
}

/// uc: ScriptedPawn.EnterWorld, ScriptedPawn.LeaveWorld, ScriptedPawn.PutInWorld, ScriptedPawn.SetHomeBase
#[allow(clippy::type_complexity)]
pub fn world_system(
    mut commands: Commands,
    level: Res<LevelRes>,
    mut blockers: ResMut<Blockers>,
    mut hits: ResMut<crate::damage::PawnHits>,
    mut q: Query<(
        Entity,
        &mut Npc,
        &mut Deco,
        &mut Visibility,
        Option<&OutOfWorld>,
    )>,
) {
    let _prof = crate::prof::scope("ai::world_system");
    let reqs: Vec<WorldReq> = WORLD
        .lock()
        .map(|mut w| std::mem::take(&mut *w))
        .unwrap_or_default();
    if reqs.is_empty() {
        return;
    }
    for r in reqs {
        for (e, mut npc, mut deco, mut vis, out) in &mut q {
            let class = level.0.actors[npc.actor].class.as_str();
            let tag = name_of(&level.0.actors[npc.actor].props, "Tag");
            let dead = npc.state == NpcState::Dead;
            match &r {
                WorldReq::Leave(sel) if sel_matches_tag(sel, class, &npc.bind_name, &tag, npc.actor) && out.is_none() => {
                    if let Some(c) = blockers.list.get_mut(npc.blocker) {
                        commands.entity(e).insert((
                            OutOfWorld {
                                radius: c.radius,
                                height: c.height,
                            },
                        ));
                        c.radius = 0.0;
                    }
                    vis.set_if_neq(Visibility::Hidden);
                    crate::scriptworld::mark_hidden(npc.actor, true);
                    println!("LEAVEWORLD {class} {tag}");
                }
                WorldReq::KnockOut(sel) if sel_matches_tag(sel, class, &npc.bind_name, &tag, npc.actor) && !dead => {
                    hits.0.push(crate::damage::PawnHit { world: false,
                        blocker: npc.blocker,
                        damage: 10000.0,
                        damage_type: "KnockedOut",
                        hit_loc: deco.body.location,
                        attacker: Some(npc.blocker),
                        attacker_pos: deco.body.location,
                    });
                }
                WorldReq::Enter(sel) if sel_matches_tag(sel, class, &npc.bind_name, &tag, npc.actor) => {
                    if let Some(o) = out {
                        if let Some(c) = blockers.list.get_mut(npc.blocker) {
                            c.radius = o.radius;
                            c.height = o.height;
                            c.center = deco.body.location;
                        }
                        commands.entity(e).remove::<OutOfWorld>();
                        vis.set_if_neq(Visibility::Inherited);
                        crate::scriptworld::mark_hidden(npc.actor, false);
                        println!("ENTERWORLD {}", npc.bind_name);
                    }
                }
                WorldReq::Vanish(b) if *b == npc.blocker && !dead => {
                    if let Some(c) = blockers.list.get_mut(npc.blocker) {
                        c.radius = 0.0;
                        c.height = 0.0;
                    }
                    npc.state = NpcState::Dead;
                    commands.entity(e).try_despawn();
                }
                WorldReq::Destroy(sel) if sel_matches_tag(sel, class, &npc.bind_name, &tag, npc.actor) && !dead => {
                    if let Some(c) = blockers.list.get_mut(npc.blocker) {
                        c.radius = 0.0;
                    }
                    npc.state = NpcState::Dead;
                    commands.entity(e).try_despawn();
                    println!("DESTROY {} {}", class, npc.bind_name);
                }
                WorldReq::Kill(sel)
                    if sel_matches_tag(sel, class, &npc.bind_name, &tag, npc.actor) && !dead && out.is_none() =>
                {
                    // Mission01: HealthTorso = 0, TakeDamage(1, self, 'Shot'), inventory deleted.
                    npc.arsenal.clear();
                    npc.weapon = None;
                    npc.ammo_left.clear();
                    hits.0.push(crate::damage::PawnHit { world: false,
                        blocker: npc.blocker,
                        damage: 10000.0,
                        damage_type: "Shot",
                        hit_loc: deco.body.location,
                        attacker: Some(npc.blocker),
                        attacker_pos: deco.body.location,
                    });
                }
                WorldReq::Disable(sel) if sel_matches_tag(sel, class, &npc.bind_name, &tag, npc.actor) && !dead && npc.hp_body.robot => {
                    npc.emp_hp = 0.0;
                    npc.state = NpcState::Stunned(1.0e9);
                    npc.target = None;
                    npc.anim = "";
                    println!("PAWN {class} {tag} disabled by a trigger");
                }
                WorldReq::LoopAnim(sel, a) if sel_matches_tag(sel, class, &npc.bind_name, &tag, npc.actor) && !dead => {
                    npc.script_loop = Some(a);
                    npc.target = None;
                    npc.state = NpcState::Idle;
                }
                WorldReq::Rebind(sel, new, check)
                    if sel_matches_tag(sel, class, &npc.bind_name, &tag, npc.actor)
                        && check.as_ref().is_none_or(|c| c == &npc.bind_name) =>
                {
                    npc.bind_name = new.clone();
                    crate::consys::rebind(npc.blocker, new);
                    println!("REBIND {class} {tag} -> {new}");
                }
                WorldReq::Ignite(sel) if sel_matches_tag(sel, class, &npc.bind_name, &tag, npc.actor) && !dead && out.is_none() => {
                    // Set alight the way fire damage does it.
                    hits.0.push(crate::damage::PawnHit { world: false,
                        blocker: npc.blocker,
                        damage: 1.0,
                        damage_type: "Flamed",
                        hit_loc: deco.body.location,
                        attacker: None,
                        attacker_pos: deco.body.location,
                    });
                }
                WorldReq::Teleport(sel, pos, yaw) | WorldReq::TeleportOrders(sel, pos, yaw, _)
                    if sel_matches_tag(sel, class, &npc.bind_name, &tag, npc.actor) && !dead =>
                {
                    // SetLocation -> FarMoveActor: a spot whose cylinder dips into the world is nudged out
                    // (FindSpot) - SpawnPoints sit low (PaulTeleport is 15 units off the dock).
                    let ext = DVec3::new(npc.params.radius, npc.params.radius, npc.params.height);
                    let top = *pos + DVec3::new(0.0, 0.0, npc.params.height);
                    let h = level.0.collision.trace(top, *pos, ext);
                    let pos = &(if h.fraction < 1.0 { top + (*pos - top) * h.fraction } else { *pos });
                    println!("TELEPORT {} -> {:.0},{:.0},{:.0}", npc.bind_name, pos.x, pos.y, pos.z);
                    deco.body.location = *pos;
                    deco.body.velocity = DVec3::ZERO;
                    if let Some(b) = npc.body.as_mut() {
                        b.location = *pos;
                        b.velocity = DVec3::ZERO;
                    }
                    let y = *yaw as f64 / 65536.0 * std::f64::consts::TAU;
                    npc.yaw = y;
                    npc.home = *pos;
                    npc.home_yaw = y;
                    npc.use_home = true;
                    npc.orders = Orders::Standing;
                    npc.route = None;
                    npc.orders_failed = false;
                    if let Some(c) = blockers.list.get_mut(npc.blocker) {
                        c.center = *pos;
                    }
                    if let WorldReq::TeleportOrders(sel, _, _, o) = &r {
                        if !o.eq_ignore_ascii_case("Standing") {
                            crate::triggers::push_order(crate::triggers::PawnOrder::Script {
                                sel: sel.clone(),
                                orders: o.clone(),
                                orders_tag: String::new(),
                            });
                        }
                    }
                }
                WorldReq::Hunt(sel, at) if sel_matches_tag(sel, class, &npc.bind_name, &tag, npc.actor) && !dead && out.is_none() => {
                    if npc.state == NpcState::Idle {
                        npc.set_seek_location(*at, SeekKind::Guess, false);
                        npc.enter_seeking();
                    }
                }
                WorldReq::Invincible(sel, on) if sel_matches_tag(sel, class, &npc.bind_name, &tag, npc.actor) => {
                    npc.hp_body.invincible = *on;
                }
                WorldReq::MinParts(sel, m) if sel_matches_tag(sel, class, &npc.bind_name, &tag, npc.actor) && !dead => {
                    // Ours keeps arms before legs.
                    let want = [m[0], m[1], m[4], m[5], m[2], m[3]];
                    for (p, w) in npc.hp_body.parts.iter_mut().zip(want) {
                        *p = p.max(w);
                    }
                    npc.hp_body.total();
                }
                WorldReq::MinHealth(sel, v) if sel_matches_tag(sel, class, &npc.bind_name, &tag, npc.actor) => {
                    npc.min_health = *v;
                }
                WorldReq::Number(sel, what, v) if sel_matches_tag(sel, class, &npc.bind_name, &tag, npc.actor) => match *what {
                    "groundspeed" => npc.params.ground_speed = v.max(0.0) as f64,
                    "sightradius" => npc.sight_radius = v.max(0.0) as f64,
                    "emphitpoints" => npc.emp_hp = v.max(0.0),
                    "baseaccuracy" => npc.base_accuracy = *v,
                    // (smartai.rs works these out each frame from what the pawn started with.)
                    s => {
                        let now = [npc.vis_threshold, npc.hear_threshold, npc.surprise, npc.enemy_timeout];
                        let mut from = npc.smart.base.unwrap_or(now);
                        let i = ["visibilitythreshold", "hearingthreshold", "surpriseperiod", "enemytimeout"].iter().position(|n| *n == s);
                        if let Some(i) = i {
                            from[i] = *v;
                            npc.smart.base = Some(from);
                            [npc.vis_threshold, npc.hear_threshold, npc.surprise, npc.enemy_timeout] = from;
                        }
                    }
                },
                WorldReq::Give(sel, what, n) if sel_matches_tag(sel, class, &npc.bind_name, &tag, npc.actor) && !dead => {
                    if env_on!("DXVIEW_SCRIPTLOG") {
                        println!("PAWN #{} ({class}) is handed {n} {what}", npc.actor);
                    }
                    npc.handed.push((what.clone(), *n));
                }
                WorldReq::Whole(sel) if sel_matches_tag(sel, class, &npc.bind_name, &tag, npc.actor) && !dead => {
                    npc.hp_body.defaults = npc.hp_body.parts;
                    npc.hp_body.total();
                }
                WorldReq::Part(sel, i, v) if sel_matches_tag(sel, class, &npc.bind_name, &tag, npc.actor) && !dead => {
                    npc.hp_body.parts[*i] = *v;
                    npc.hp_body.total();
                }
                WorldReq::Side(sel, side) if sel_matches_tag(sel, class, &npc.bind_name, &tag, npc.actor) => {
                    npc.alliance = side.clone();
                    npc.alliances.own = side.clone();
                    npc.alliances.change_ally(side, 1.0, true, false);
                }
                WorldReq::HomeHere(sel) if sel_matches_tag(sel, class, &npc.bind_name, &tag, npc.actor) && !dead => {
                    npc.home = deco.body.location;
                    npc.home_yaw = npc.yaw;
                    npc.use_home = true;
                }
                WorldReq::HomeAt(sel, pos, yaw) if sel_matches_tag(sel, class, &npc.bind_name, &tag, npc.actor) && !dead => {
                    npc.home = *pos;
                    npc.home_yaw = *yaw as f64 / 65536.0 * std::f64::consts::TAU;
                    npc.use_home = true;
                }
                WorldReq::KillShot(sel) if sel_matches_tag(sel, class, &npc.bind_name, &tag, npc.actor) && !dead => {
                    npc.hp_body.invincible = false;
                    hits.0.push(crate::damage::PawnHit { world: false,
                        blocker: npc.blocker,
                        damage: 10000.0,
                        damage_type: "Shot",
                        hit_loc: deco.body.location,
                        attacker: Some(npc.blocker),
                        attacker_pos: deco.body.location,
                    });
                }
                WorldReq::Killswitch(sel) if sel_matches_tag(sel, class, &npc.bind_name, &tag, npc.actor) && !dead => {
                    npc.hp_body.invincible = false;
                    npc.killswitch = Some(0.0);
                    npc.target = None;
                    npc.route = None;
                    println!("KILLSWITCH {}", npc.bind_name);
                }
                WorldReq::Face(sel, at) if sel_matches_tag(sel, class, &npc.bind_name, &tag, npc.actor) && !dead => {
                    let d = *at - deco.body.location;
                    npc.yaw = d.y.atan2(d.x);
                    npc.pause_yaw = Some(npc.yaw);
                }
                _ => {}
            }
        }
    }
}
