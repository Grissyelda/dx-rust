//! Animals that eat: finding a body, walking to it, taking bites.

use super::*;

/// An animal that eats bodies (Animal with a FoodClass: Karkians and Greasels): how much a bite takes off the
/// body, how much it gives back, whether it spills blood, and whether it stops now and then between bites.
pub struct Diet {
    pub(super) bite: f32,
    pub(super) heal: f32,
    pub(super) messy: bool,
    pub(super) pauses: bool,
    pub(super) full_health: f32,
    /// Hurt lately: it won't be lured from a fight (Animal.aggressiveTimer), and the health it had last.
    pub(super) upset: f32,
    pub(super) had: f32,
}

impl Diet {
    pub(super) fn new(p: &[Property]) -> Option<Box<Diet>> {
        let eats_bodies = matches!(find(p, "FoodClass"), Some(Value::Path(c)) if c.to_ascii_lowercase().ends_with("carcass"));
        if !eats_bodies {
            return None;
        }
        let iv = |n: &str, d: f32| match find(p, n) {
            Some(Value::Int(v)) => *v as f32,
            Some(Value::Float(v)) => *v,
            _ => d,
        };
        let bv = |n: &str| matches!(find(p, n), Some(Value::Bool(true)));
        Some(Box::new(Diet {
            bite: iv("FoodDamage", 5.0),
            heal: iv("FoodHealth", 2.0),
            messy: bv("bMessyEater"),
            pauses: bv("bPauseWhenEating"),
            full_health: iv("Health", 100.0),
            upset: 0.0,
            had: 0.0,
        }))
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum MealPhase {
    /// Walking up to the body.
    GoTo,
    /// Turning to face it.
    Turn,
    Begin,
    Chew,
    End,
    /// Looking up from the meal for a moment.
    Pause,
}

impl MealPhase {
    pub(super) fn anim(self) -> Option<&'static str> {
        match self {
            MealPhase::GoTo | MealPhase::Turn => None,
            MealPhase::Begin => Some("EatBegin"),
            MealPhase::Chew => Some("Eat"),
            MealPhase::End => Some("EatEnd"),
            MealPhase::Pause => Some("BreatheLight"),
        }
    }
}

/// A meal in progress: which body (its blocker), where it lies, how close is close enough, the phase and its
/// clock, and how long the walk there has taken.
pub struct Meal {
    pub(super) body: usize,
    pub(super) at: DVec3,
    pub(super) reach: f64,
    pub(super) phase: MealPhase,
    pub(super) t: f32,
    pub(super) walking: f32,
    /// It left the player for it (an overhaul's perk Tactical Distraction).
    pub(super) lured: bool,
}

impl Npc {
    /// A lured animal has eyes for its meal alone, until somebody hurts it.
    pub(super) fn lured(&self) -> bool {
        self.meal.as_ref().is_some_and(|m| m.lured) && self.diet.as_ref().is_some_and(|d| d.upset <= 0.0)
    }
}

/// Bites taken out of bodies this frame: (the body's blocker, damage). Drained by the dead pawn's own tick.
pub(super) static BITES: std::sync::Mutex<Vec<(usize, f32)>> = std::sync::Mutex::new(Vec::new());

/// Looking for a meal (Animal.Tick): while going about its orders (and seen by the player lately - deviation:
/// or within 2500 of him, as ours only times pawns far off), every half second, the nearest body on dry ground
/// within 400, or within 800 if it can see it, that it can walk up to. A meal under way is dropped when its body
/// is gone, in water or falling.
// uc: Animal.Tick
// uc: Animal.InterestedInFood
// uc: Animal.IsValidFood
// uc: Animal.GetFeedSpot
// uc: Animal.GetMaxDistance
// uc: Animal.IsInRange
pub(super) fn look_for_food(npc: &mut Npc, lvl: &dx_level::Level, me: &Cylinder, pawns: &[Snap], player: DVec3, now: f32, dt: f32) {
    if npc.diet.is_none() || npc.state == NpcState::Dead {
        npc.meal = None;
        return;
    }
    let has = npc.hp_body.health;
    if let Some(d) = npc.diet.as_mut() {
        d.upset = if has < d.had { UPSET } else { (d.upset - dt).max(0.0) };
        d.had = has;
    }
    let valid = |s: &Snap| s.meat && s.on_ground && crate::actors::water_at(lvl, s.pos).is_none();
    if let Some(m) = npc.meal.as_mut() {
        match pawns.iter().find(|s| s.blocker == m.body).filter(|s| valid(s)) {
            Some(s) => m.at = s.pos,
            None => {
                npc.meal = None;
                npc.anim = "";
            }
        }
        if npc.state != NpcState::Idle {
            npc.meal = None;
        }
        return;
    }
    let calm = npc.diet.as_ref().is_some_and(|d| d.upset <= 0.0);
    let after_player = npc.state == NpcState::Seeking || (npc.state == NpcState::Attacking && npc.target == Some(Target::Player));
    let lured = calm && after_player && crate::perks::has("PerkTacticalDistraction");
    let interested = lured || npc.state == NpcState::Idle
        && !npc.sitting
        && matches!(npc.orders, Orders::Wandering | Orders::Standing | Orders::Patrolling)
        && (now - npc.last_rendered < 10.0 || me.center.distance(player) < 2500.0);
    if !interested {
        npc.food_scan = 0.0;
        return;
    }
    npc.food_scan += dt;
    if npc.food_scan <= 0.5 {
        return;
    }
    npc.food_scan = 0.0;
    let eye = me.center + DVec3::Z * me.height * 0.8;
    let mut best: Option<(f64, &Snap)> = None;
    for s in pawns.iter().filter(|s| valid(s)) {
        let d = s.pos.distance(me.center);
        let near = d < 400.0 || (d < 800.0 && lvl.collision.trace(eye, s.pos, DVec3::ZERO).fraction >= 1.0);
        if near && best.is_none_or(|(bd, _)| d < bd) {
            best = Some((d, s));
        }
    }
    let Some((d, s)) = best else { return };
    // Close enough to eat: touching it (its radius and ours) plus a little.
    let reach = DEFAULT_BODY_RADIUS + npc.params.radius;
    if d > reach + 20.0 && direction_reachable_v(lvl, me.center, &npc.params, s.pos - me.center, 0.0, reach).is_none() {
        return;
    }
    if env_on!("DXVIEW_EATLOG") {
        println!("EAT {} goes for body {} ({:.0} away)", lvl.actors[npc.actor].name, s.blocker, d);
    }
    if lured {
        npc.target = None;
        npc.state = NpcState::Idle;
        npc.readiness = 0.0;
        npc.seek = None;
    }
    npc.meal = Some(Meal { body: s.blocker, at: s.pos, reach, phase: MealPhase::GoTo, t: 0.0, walking: 0.0, lured });
    npc.route = None;
}

/// Seconds an animal stays angry after it is hurt.
const UPSET: f32 = 10.0;

/// A body's collision radius (DeusExCarcass), for how close an animal gets to eat it.
pub(super) const DEFAULT_BODY_RADIUS: f64 = 20.0;

/// The meal (Animal state Eating): walk up, turn to the body, EatBegin, then Eat over and over - each bite
/// takes FoodDamage off the body, spills blood if messy and gives FoodHealth back, up to full health. One that
/// pauses while eating stops one time in ten after a bite (EatEnd, a look round, then back at it).
// uc: Animal.Eating.BeginState
// uc: Animal.Eating:Begin
// uc: Animal.Eating:GoToFood
// uc: Animal.Eating:TurnToFood
// uc: Animal.Eating:PauseEating
// uc: Animal.Eating:StartEating
// uc: Animal.Eating:Eat
// uc: Animal.Eating:StopEating
// uc: Animal.Chomp
// uc: Animal.Munch
// uc: Animal.SpewBlood
// uc: Animal.GetChompPosition
// uc: Animal.PlayStartEating
// uc: Animal.PlayEating
// uc: Animal.PlayStopEating
// uc: Animal.PlayPauseWhenEating
// uc: Animal.PlayEatingSound
// uc: Animal.Eating.Tick
// uc: Animal.Eating.EndState
// uc: Karkian.PlayEatingSound
// uc: Karkian.GetChompPosition
// uc: Karkian.PlayPauseWhenEating
// uc: Greasel.PlayEating
// uc: Greasel.PlayEatingSound
// uc: Greasel.GetChompPosition
// uc: Greasel.SpewBlood
pub(super) fn eat_step(npc: &mut Npc, an: &mut Animated, lvl: &dx_level::Level, me: &Cylinder, blood: &mut crate::effects::BloodFx, dt: f32) -> DVec3 {
    let clip_len = |name: &str| {
        lvl.mesh_actors[an.mesh_actor]
            .anim
            .as_ref()
            .and_then(|a| Clip::named(&a.mesh, name, false))
            .map(|c| (c.frames as f32 - 1.0).max(1.0) / c.rate.max(1.0))
            .unwrap_or(0.8)
    };
    let pauses = diet_pauses(npc);
    let Some(m) = npc.meal.as_mut() else { return DVec3::ZERO };
    let to = m.at - me.center;
    let dist = to.truncate().length();
    let want = to.y.atan2(to.x);
    m.t += dt;
    match m.phase {
        MealPhase::GoTo => {
            m.walking += dt;
            if dist <= m.reach + 20.0 {
                m.phase = MealPhase::Turn;
                m.t = 0.0;
            } else if m.walking > 8.0 {
                // Couldn't get there.
                npc.meal = None;
                return DVec3::ZERO;
            } else {
                npc.yaw = turn_toward(npc.yaw, want, npc.yaw_rate * dt as f64);
                return to.truncate().extend(0.0).normalize_or_zero();
            }
        }
        MealPhase::Turn => {
            npc.yaw = turn_toward(npc.yaw, want, npc.yaw_rate * dt as f64);
            let off = (want - npc.yaw + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI;
            if off.abs() < 0.15 || m.t > 2.0 {
                m.phase = MealPhase::Begin;
                m.t = 0.0;
            }
        }
        MealPhase::Begin => {
            if dist > m.reach + 20.0 {
                m.phase = MealPhase::GoTo;
                m.walking = 0.0;
            } else if m.t >= clip_len("EatBegin") {
                m.phase = MealPhase::Chew;
                m.t = 0.0;
            }
        }
        MealPhase::Chew => {
            if m.t >= clip_len("Eat") {
                m.t = 0.0;
                let diet = npc.diet.as_deref().unwrap();
                if dist <= m.reach + 20.0 {
                    // The chewing sound each kind plays (PlayEatingSound).
                    let class = crate::tnmpawn::kind(&lvl.actors[npc.actor].class).to_ascii_lowercase();
                    let snd = if class.contains("karkian") {
                        Some("DeusExSounds.Animal.KarkianEat")
                    } else if class.contains("greasel") {
                        Some("DeusExSounds.Animal.GreaselEat")
                    } else {
                        None
                    };
                    if let Some(snd) = snd {
                        crate::sound::play(snd, me.center, 1.0, 1024.0, 1.0);
                    }
                    if let Ok(mut b) = BITES.lock() {
                        b.push((m.body, diet.bite));
                    }
                    if env_on!("DXVIEW_EATLOG") {
                        println!("EAT {} bites body {} for {}", lvl.actors[npc.actor].name, m.body, diet.bite);
                    }
                    if diet.messy {
                        // In front of its mouth: where it stands, one radius ahead.
                        let mouth = me.center + DVec3::new(npc.yaw.cos(), npc.yaw.sin(), 0.0) * npc.params.radius;
                        blood.0.push((mouth, DVec3::Z));
                    }
                    let b = &mut npc.hp_body;
                    b.health = (b.health + diet.heal).min(diet.full_health);
                }
                if diet.pauses && crate::sound::frand() <= 0.1 {
                    m.phase = MealPhase::End;
                }
            }
        }
        MealPhase::End => {
            if m.t >= clip_len("EatEnd") {
                m.phase = if pauses && crate::sound::frand() < 0.4 { MealPhase::Pause } else { MealPhase::GoTo };
                m.t = 0.0;
                m.walking = 0.0;
            }
        }
        MealPhase::Pause => {
            if m.t >= 1.0 + crate::sound::frand() * 2.0 {
                m.phase = MealPhase::Begin;
                m.t = 0.0;
            }
        }
    }
    DVec3::ZERO
}

pub(super) fn diet_pauses(npc: &Npc) -> bool {
    npc.diet.as_deref().is_some_and(|d| d.pauses)
}

/// Bites taken out of this body since last frame.
pub(super) fn take_bites(blocker: usize) -> f32 {
    let Ok(mut b) = BITES.lock() else { return 0.0 };
    let mut sum = 0.0;
    b.retain(|(k, d)| {
        if *k == blocker {
            sum += d;
            false
        } else {
            true
        }
    });
    sum
}
