//! What goes on hurting after the hit: poison, bleeding, fire.

use super::*;

/// Damage over time on a pawn, apart from the rest of its state: ScriptedPawn.UpdatePoison (`poison_counter` more
/// doses of PoisonEffect every 2 s) and GMDX's UpdateBleed (Hemorrhage: `bleed_counter` more BleedEffect ticks of
/// `bleed_damage`, one a second). Started by npc_system's damage handling, ticked by `afflictions_system`.
#[derive(Component, Default, Clone, Debug)]
pub struct Afflictions {
    pub poison_counter: u32,
    pub poison_timer: f32,
    pub poison_damage: f32,
    pub poisoner: Option<usize>,
    pub bleed_counter: u32,
    pub bleed_timer: f32,
    pub bleed_damage: f32,
}

impl Afflictions {
    /// One frame: the doses that fall due, as hits on the pawn (`at` is its centre).
    /// uc: ScriptedPawn.UpdatePoison
    pub fn tick(&mut self, dt: f32, blocker: usize, at: DVec3, out: &mut Vec<crate::damage::PawnHit>) {
        if self.poison_counter > 0 {
            self.poison_timer += dt;
            if self.poison_timer >= 2.0 {
                self.poison_timer = 0.0;
                self.poison_counter -= 1;
                out.push(crate::damage::PawnHit { world: false,
                    blocker,
                    damage: self.poison_damage,
                    damage_type: "PoisonEffect",
                    hit_loc: at,
                    attacker: self.poisoner,
                    attacker_pos: at,
                });
            }
        }
        if self.bleed_counter > 0 {
            self.bleed_timer += dt;
            if self.bleed_timer >= 1.0 {
                self.bleed_timer = 0.0;
                self.bleed_counter -= 1;
                if self.bleed_damage > 0.0 {
                    out.push(crate::damage::PawnHit { world: false,
                        blocker,
                        damage: self.bleed_damage,
                        damage_type: "BleedEffect",
                        hit_loc: at,
                        attacker: None,
                        attacker_pos: at,
                    });
                }
            }
        }
    }
}

/// Poison and bleeding doses on living pawns in the world, queued as hits for npc_system (which runs after).
/// uc: ScriptedPawn.UpdatePoison
pub fn afflictions_system(
    time: Res<Time>,
    blockers: Res<crate::actors::Blockers>,
    mut q: Query<(&Npc, &mut Afflictions), Without<OutOfWorld>>,
    mut hits: ResMut<crate::damage::PawnHits>,
) {
    let dt = time.delta_secs();
    for (npc, mut aff) in &mut q {
        if npc.state == NpcState::Dead || npc.body.is_none() || (aff.poison_counter == 0 && aff.bleed_counter == 0) {
            continue;
        }
        let Some(c) = blockers.list.get(npc.blocker) else { continue };
        aff.tick(dt, npc.blocker, c.center, &mut hits.0);
    }
}

/// Bleeding (ScriptedPawn.Tick): blood drops while bleedRate lasts.
/// uc: ScriptedPawn.Tick, ScriptedPawn.SpurtBlood
pub(super) fn bleed_tick(npc: &mut Npc, me: &Cylinder, drips: &mut crate::effects::BloodDrips, dt: f32) {
    // Bleeding (ScriptedPawn.Tick): drops every ((1 - rate) + 0.1) / clamp(speed / 512, 0.05, 1) seconds.
    if npc.bleed_rate > 0.0 && npc.can_bleed {
        let speed = npc.body.as_ref().map_or(0.0, |b| b.velocity.length()) as f32;
        let period =
            ((1.0 - npc.bleed_rate.clamp(0.0, 1.0)) + 0.1) / (speed / 512.0).clamp(0.05, 1.0);
        npc.drop_counter += dt;
        while npc.drop_counter >= period {
            npc.drop_counter -= period;
            drips.0.push(me.center + DVec3::Z * npc.params.height * 0.5);
        }
        npc.bleed_rate -= dt / npc.clot_period.max(0.1);
        if npc.bleed_rate <= 0.0 {
            npc.bleed_rate = 0.0;
            npc.drop_counter = 0.0;
        }
    }
}

/// Burning (ScriptedPawn.Tick / Timer UpdateFire): fire damage, going out, and state Burning.
/// uc: ScriptedPawn.UpdateFire, ScriptedPawn.ExtinguishFire, ScriptedPawn.ZoneChange, ScriptedPawn.Timer
pub(super) fn burn_tick(
    npc: &mut Npc,
    lvl: &dx_level::Level,
    me: &Cylinder,
    hp: &mut PawnHealth,
    new_hits: &mut Vec<crate::damage::PawnHit>,
    dt: f32,
) {
    // Burning (ScriptedPawn.Tick / Timer UpdateFire): 5 off the torso every second for BurnPeriod; when that
    // kills, a final 10 'Burned'. While alight the pawn is in state Burning.
    if let Some(t) = npc.on_fire {
        let t = t + dt;
        npc.burn_tick += dt;
        if npc.burn_tick >= 1.0 {
            npc.burn_tick -= 1.0;
            npc.hp_body.parts[1] -= 5.0;
            npc.hp_body.total();
            hp.0.insert(npc.blocker, npc.hp_body.health);
            if npc.hp_body.health <= 0.0 {
                new_hits.push(crate::damage::PawnHit { world: false,
                    blocker: npc.blocker,
                    damage: 10.0,
                    damage_type: "Burned",
                    hit_loc: me.center,
                    attacker: None,
                    attacker_pos: me.center,
                });
                npc.on_fire = None;
            }
        }
        if npc.on_fire.is_some() {
            npc.on_fire = if t >= npc.burn_period { None } else { Some(t) };
        }
        // ZoneChange into water (bCanSwim): ExtinguishFire.
        if npc.on_fire.is_some() && npc.can_swim && crate::actors::water_at(lvl, me.center).is_some() {
            npc.on_fire = None;
            println!("PAWN {} put out in the water", lvl.actors[npc.actor].name);
        }
        if npc.on_fire.is_some()
            && !matches!(
                npc.state,
                NpcState::Burning
                    | NpcState::TakingHit(_)
                    | NpcState::RubbingEyes(_)
                    | NpcState::Dead
            )
        {
            npc.state = NpcState::Burning;
            npc.route = None;
            npc.flee_dest = None;
            npc.weapon_drawn = false;
            npc.seek = None;
        }
    }
}

#[cfg(test)]
mod affliction_tests {
    use super::Afflictions;
    use glam::DVec3;

    #[test]
    fn poison_doses_every_two_seconds() {
        // StartPoison: eight doses, two seconds apart, each PoisonEffect for the dart's damage, from the poisoner.
        let mut a = Afflictions { poison_counter: 8, poison_damage: 5.0, poisoner: Some(3), ..Default::default() };
        let mut out = Vec::new();
        for _ in 0..(20 * 60) {
            a.tick(1.0 / 60.0, 7, DVec3::ZERO, &mut out);
        }
        assert_eq!(out.len(), 8);
        assert!(out.iter().all(|h| h.damage_type == "PoisonEffect" && h.damage == 5.0 && h.attacker == Some(3) && h.blocker == 7));
        assert_eq!(a.poison_counter, 0);
    }

    #[test]
    fn bleed_ticks_every_second() {
        // GMDX StartBleed: 16 BleedEffect ticks a second apart; no damage tick when the bleed damage rounds to 0.
        let mut a = Afflictions { bleed_counter: 16, bleed_damage: 2.0, ..Default::default() };
        let mut out = Vec::new();
        for _ in 0..(20 * 60) {
            a.tick(1.0 / 60.0, 1, DVec3::ZERO, &mut out);
        }
        assert_eq!(out.len(), 16);
        assert!(out.iter().all(|h| h.damage_type == "BleedEffect" && h.attacker.is_none()));
        let mut b = Afflictions { bleed_counter: 4, bleed_damage: 0.0, ..Default::default() };
        out.clear();
        for _ in 0..(6 * 60) {
            b.tick(1.0 / 60.0, 1, DVec3::ZERO, &mut out);
        }
        assert!(out.is_empty());
        assert_eq!(b.bleed_counter, 0);
    }
}
