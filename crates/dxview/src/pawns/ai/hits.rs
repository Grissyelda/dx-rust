//! Damage to pawns: where it landed, what it did, how they take it, how they die.

use super::*;

/// What `apply_hits` reads and writes besides the pawn: the level, the other pawns' snapshot, and the outputs
/// (noises, flags, takedowns, explosions, drops, health records, gibs, blood).
pub(super) struct HitCx<'a> {
    pub(super) lvl: &'a dx_level::Level,
    pub(super) pawns: &'a [Snap],
    pub(super) player_center: DVec3,
    pub(super) now: f32,
    pub(super) blockers: &'a mut Blockers,
    pub(super) new_noises: &'a mut Vec<Noise>,
    pub(super) flags: &'a mut GameFlags,
    pub(super) takedowns: &'a mut Takedowns,
    pub(super) booms: &'a mut crate::explosion::Explosions,
    pub(super) weapon_drops: &'a mut WeaponDrops,
    pub(super) hp: &'a mut PawnHealth,
    pub(super) gibs: &'a mut crate::effects::Gibs,
    pub(super) drips: &'a mut crate::effects::BloodDrips,
    pub(super) attackers: &'a mut LastAttacker,
}

/// Damage taken since last frame (ScriptedPawn.TakeDamage / HandleDamage and the reaction to it): the hits on this
/// pawn, applied in order. Returns true when the pawn died (or was knocked out) from them.
/// uc: ScriptedPawn.TakeDamage, ScriptedPawn.TakeDamageBase, ScriptedPawn.FilterDamageType, ScriptedPawn.GotoDisabledState, Robot.TakeDamageBase, Robot.IgnoreDamageType, Animal.ModifyDamage, Animal.GotoDisabledState, Karkian.FilterDamageType, Greasel.FilterDamageType, Gray.FilterDamageType
#[allow(clippy::too_many_arguments)]
pub(super) fn apply_hits(list: Vec<crate::damage::PawnHit>, npc: &mut Npc, deco: &mut Deco, an: &mut Animated, aff: &mut Afflictions, cx: &mut HitCx) -> bool {
    let HitCx { lvl, pawns, .. } = *cx;
    let (player_center, now) = (cx.player_center, cx.now);
    let snap_of = |b: usize| pawns.iter().find(|p| p.blocker == b);
    let snap_of_hostile = |npc: &Npc, t: Target| -> bool {
        match t {
            Target::Player => npc.hates("Player"),
            Target::Pawn(b) => snap_of(b).is_some_and(|p| npc.hates(&p.alliance) || p.alliances.hostile_to(&npc.alliance)),
        }
    };
        let center = cx.blockers.list[npc.blocker].center;
        // Multiplayer, tougher enemies (room rule): every hit counts for less the more players there are.
        let toughness = crate::netplay::health_scale();
        // The Nameless Mod's PawnHealth (TNMGameInfo.ReduceDamage): the player's damage times the difficulty's value.
        let pawn_health = crate::tnmmode::player_damage_mult();
        for mut h in list {
            if h.attacker.is_none() && !h.world && h.damage > 0.0 {
                crate::hud::hit_told(now);
            }
            if toughness != 1.0 {
                h.damage /= toughness;
            }
            if h.attacker.is_none() && !h.world && pawn_health != 1.0 {
                h.damage *= pawn_health;
            }
            // The Nameless Mod's gloves (TNMPawn / TNMRobot TakeDamage): stun gloves hit for one point and stun
            // (animals take the prod's way out); shock gloves are an EMP blow at 2.5x - robots take only that,
            // people a knock-out blow too; ban gloves remove the pawn (deviation: BanInfo's effect isn't ported, the
            // body is blown apart instead).
            FIST_STUN.with(|c| c.set(None));
            if let Some(t) = npc.hp_body.tnm.as_mut() {
                let original = h.damage_type;
                let mut banned = false;
                let (robot, health) = (npc.hp_body.robot, npc.hp_body.max_health);
                if matches!(crate::tnmpawn::pre_hit(&mut h, t, robot, health, now as f64, &mut banned), crate::tnmpawn::Pre::Skip) {
                    continue;
                }
                if banned && !robot {
                    crate::tnmban::start(npc.blocker);
                }
                if original == "Fat" && h.damage_type == "Exploded" && h.attacker.is_none() && !h.world {
                    crate::tnmach::unlock("achPHAT");
                }
                if let Some(s) = crate::tnmpawn::stun_secs(original) {
                    FIST_STUN.with(|c| c.set(Some(s)));
                }
            }
            match h.damage_type {
                "FistStunned" => {
                    if !npc.animal {
                        h.damage = 1.0;
                        FIST_STUN.with(|c| c.set(Some(4.0)));
                    }
                    h.damage_type = "Stunned";
                }
                "FistEMP" => {
                    if npc.hp_body.robot {
                        h.damage *= 2.5;
                        h.damage_type = "EMP";
                    } else {
                        h.damage_type = "KnockedOut";
                    }
                }
                // The ban gloves: robots blow apart as before; anyone else gets the mod's own ban (tnmban.rs).
                "Banned" => {
                    h.damage = 100_000.0;
                    if npc.hp_body.robot {
                        h.damage_type = "Exploded";
                    } else {
                        crate::tnmban::start(npc.blocker);
                        h.damage_type = "Shot";
                    }
                }
                _ => {}
            }
            // FilterDamageType overrides: Karkians, Greasels and Grays shrug off gas; Grays also radiation and
            // fire. Animal.ModifyDamage zeroes 'Stunned' (prods don't work on animals).
            let cls = crate::tnmpawn::kind(lvl.actors[npc.actor].class.as_str());
            if matches!(cls, "Karkian" | "KarkianBaby" | "Greasel" | "Gray" | "Alien")
                && matches!(h.damage_type, "TearGas" | "HalonGas" | "PoisonGas")
            {
                continue;
            }
            if (cls == "Gray" && matches!(h.damage_type, "Radiation" | "Flamed" | "Burned"))
                || (cls == "Alien" && matches!(h.damage_type, "Radiation" | "Flamed"))
            {
                continue;
            }
            if npc.animal && h.damage_type == "Stunned" {
                // The prod does no damage to animals; ordinary ones (not transgenics) run from it.
                if !matches!(cls, "Karkian" | "KarkianBaby" | "Greasel" | "Gray") {
                    let away = (center - h.attacker_pos).truncate().normalize_or_zero();
                    let away = if away.length_squared() < 1e-6 {
                        DVec3::new(npc.yaw.cos(), npc.yaw.sin(), 0.0)
                    } else {
                        DVec3::new(away.x, away.y, 0.0)
                    };
                    npc.avoiding = 3.0;
                    npc.flee_dest = Some(center + away * 400.0);
                    npc.route = None;
                }
                continue;
            }
            // uc: ScriptedPawn.ShieldDamage
            // Class overrides of ShieldDamage / ModifyDamage / IgnoreDamageType (bosses and commandos).
            let mut h = h;
            {
                // (An overhaul's own rules see to shields themselves: scripts/flesh.rs.)
                let scale = if crate::scripts::flesh::on() { 1.0 } else { crate::pawnclass::damage_scale(cls, h.damage_type) };
                if scale <= 0.0 {
                    continue;
                }
                // A shield that soaks part of a hit flashes round the pawn.
                // uc: ScriptedPawn.DrawShield
                if scale < 1.0 && h.damage > 0.0 {
                    crate::missions::fx(crate::missions::Fx::Shield(center));
                }
                h.damage *= scale;
            }
            // A wound mark on a rebuilt body where the shot went in (bodyfx.rs).
            if !npc.hp_body.robot && matches!(h.damage_type, "Shot" | "Sabot" | "Exploded" | "Burned" | "Flamed" | "KnockedOut" | "Poison") {
                crate::bodyfx::wound(npc.blocker, h.hit_loc, h.hit_loc - h.attacker_pos, h.damage_type, h.damage);
                if npc.state != NpcState::Dead {
                    crate::flinch::hit(npc.blocker, h.hit_loc, h.hit_loc - h.attacker_pos, h.damage);
                }
            }
            let stunned = matches!(npc.state, NpcState::Stunned(_) | NpcState::RubbingEyes(_));
            // EMP: robots lose EMPHitPoints and shut down (Robot state Disabled) at zero; people don't care.
            if h.damage_type == "EMP" {
                if npc.hp_body.robot && npc.emp_hp > 0.0 {
                    npc.emp_hp -= h.damage;
                    let mid = center + DVec3::Z * npc.params.height * 0.5;
                    if npc.emp_hp > 0.0 {
                        // Hurt but still running: a shower of sparks from its middle, kept up for the rest of
                        // its life (deviation: ours gives out after a minute rather than at its destruction).
                        // uc: Robot.InitGenerator
                        // uc: Robot.DestroyGenerator
                        if !npc.sparking {
                            npc.sparking = true;
                            robot_smoke(mid, npc.blocker, center, false);
                        }
                    }
                    if npc.emp_hp <= 0.0 {
                        // Shut down: the zap, a thin smoke plume for six seconds, its ambient hum off.
                        crate::sound::play("DeusExSounds.Weapons.EMPZap", center, 1.0, ((npc.params.radius + npc.params.height) * 8.0) as f32, 2.0);
                        robot_smoke(mid, npc.blocker, center, true);
                        // Its own hum stops: the ambient loop no longer plays it.
                        crate::sound::own_ambient(npc.actor);
                        npc.emp_hp = 0.0;
                        // Disabled for good: stands where it is, holds its shut-down pose (Disabled1), reacts to
                        // nothing and can't be talked to (consys treats a disabled robot as busy).
                        // uc: Robot.Disabled.BeginState
                        // uc: Robot.Disabled.EndState
                        // uc: Robot.Disabled:Begin
                        // uc: Robot.Disabled:Disabled
                        npc.state = NpcState::Stunned(1.0e9);
                        npc.target = None;
                        npc.anim = "";
                        println!("PAWN {} disabled by EMP", lvl.actors[npc.actor].name);
                    }
                }
                continue;
            }
            // Tear gas: no damage, but the pawn turns on whoever gassed it and goes to RubbingEyes
            // (GotoDisabledState). Robots don't care.
            // FilterDamageType: halon puts a burning pawn out; then it's treated like tear gas.
            if h.damage_type == "HalonGas" {
                npc.on_fire = None;
            }
            if h.damage_type == "TearGas" || h.damage_type == "HalonGas" {
                if npc.hp_body.robot
                    || matches!(npc.state, NpcState::RubbingEyes(_))
                    || crate::pawnclass::ignores_gas_reaction(cls)
                {
                    continue;
                }
                // ReactToInjury: a provocation; the gasser only becomes the enemy if that makes them hostile.
                let (who, alliance) = match h.attacker {
                    None => (Target::Player, "Player".to_string()),
                    Some(b) => (
                        Target::Pawn(b),
                        snap_of(b).map(|p| p.alliance.clone()).unwrap_or_default(),
                    ),
                };
                if npc.hate_injury {
                    npc.alliances.provoke(&alliance, None);
                }
                if npc.alliances.hostile_to(&alliance)
                    || (who != Target::Player && snap_of_hostile(npc, who))
                {
                    npc.target = Some(who);
                    npc.last_pos = target_pos(who, player_center, &cx.blockers.list);
                    npc.last_seen = now;
                }
                npc.stand_up();
                npc.weapon_drawn = false;
                npc.route = None;
                npc.seek = None;
                let ma = &lvl.mesh_actors[an.mesh_actor];
                let start = ma
                    .anim
                    .as_ref()
                    .and_then(|a| Clip::named(&a.mesh, "RubEyesStart", false));
                let start_len = start
                    .as_ref()
                    .map(|c| (c.frames as f32 - 1.0).max(1.0) / c.rate.max(1.0))
                    .unwrap_or(0.0);
                if let Some(c) = start {
                    an.clip = Some(c);
                    npc.anim = "RubEyesStart";
                }
                npc.state = NpcState::RubbingEyes(15.0 + start_len);
                println!("PAWN {} gassed", lvl.actors[npc.actor].name);
                continue;
            }
            // Robot.TakeDamageBase, NanoVirus (scramble grenade): CrazedTimer += damage / 2 - its alliances are
            // reversed until it runs out.
            // Only a robot still running is scrambled; dropping its target makes it pick the best enemy afresh
            // from its reversed alliances on the next look (the new-target sound hook is empty).
            // uc: Robot.ReactToInjury
            // uc: ScriptedPawn.PlayNewTargetSound
            if npc.hp_body.robot && h.damage_type == "NanoVirus" && npc.emp_hp > 0.0 {
                npc.crazed += 0.5 * h.damage;
                npc.target = None;
                println!("PAWN {} scrambled for {:.0} s", lvl.actors[npc.actor].name, npc.crazed);
                continue;
            }
            let health_before = npc.hp_body.health;
            let pain_ready = npc.take_hit_timer <= 0.0;
            let target = crate::scripts::flesh::Target {
                class: &lvl.actors[npc.actor].class,
                actor: npc.actor,
                center,
                yaw: npc.yaw,
                state: npc.state.script_name(),
                stunned,
                burning: npc.on_fire.is_some(),
                human: !npc.animal && !npc.hp_body.robot,
                skins: if crate::scripts::flesh::on() { crate::scripts::flesh::skins(lvl, npc.actor) } else { Vec::new() },
            };
            // An overhaul's own rules for what a hit does, else ours.
            let struck = crate::scripts::flesh::hit(lvl, &target, &mut npc.hp_body, &h, player_center, pain_ready);
            if let Some(s) = struck.as_ref().and_then(|s| s.stun) {
                FIST_STUN.with(|c| c.set(Some(s)));
            }
            let out = struck.map(|s| s.outcome).unwrap_or_else(|| npc.hp_body.take(&h, center, npc.yaw, stunned, pain_ready));
            // TakeDamageBase: bleedRate += damage taken / (0.3 x default health), for wounds that bleed.
            if npc.can_bleed
                && !npc.hp_body.robot
                && !matches!(
                    h.damage_type,
                    "Stunned"
                        | "TearGas"
                        | "HalonGas"
                        | "PoisonGas"
                        | "Radiation"
                        | "EMP"
                        | "NanoVirus"
                        | "Drowned"
                        | "KnockedOut"
                        | "Poison"
                        | "PoisonEffect"
                )
            {
                npc.bleed_rate += (health_before - npc.hp_body.health).max(0.0)
                    / (0.3 * npc.hp_body.max_health.max(1.0));
            }
            cx.hp.0.insert(npc.blocker, npc.hp_body.health);
            cx.attackers.0.insert(npc.blocker, h.attacker);
            match out {
                crate::damage::Outcome::Ignored => {}
                crate::damage::Outcome::Died { knocked_out, fall_back } => {
                    pawn_died(npc, deco, an, &h, knocked_out, fall_back, stunned, center, cx);
                    break;
                }
                crate::damage::Outcome::Hurt { hit, pain, stunned } => pawn_hurt(npc, an, aff, &h, hit, pain, stunned, center, cx),
            }
        }
    npc.state == NpcState::Dead
}

/// A hit that killed the pawn or knocked it out (ScriptedPawn.Died / SpawnCarcass): self-destructing MIB and robots,
/// gibbing, the death or knock-out animation, the body, dropped weapons, takedown records and flags.
/// uc: ScriptedPawn.Died, ScriptedPawn.SpawnCarcass, ScriptedPawn.PlayDying, ScriptedPawn.PlayDyingSound, Robot.Explode, Robot.SpawnCarcass, ScriptedPawn.Dying:Begin, MIB.SpawnCarcass, AnnaNavarre.SpawnCarcass, GuntherHermann.SpawnCarcass
#[allow(clippy::too_many_arguments)]
pub(super) fn pawn_died(npc: &mut Npc, deco: &mut Deco, an: &mut Animated, h: &crate::damage::PawnHit, knocked_out: bool, fall_back: bool, stunned: bool, center: DVec3, cx: &mut HitCx) {
    let HitCx { lvl, pawns, .. } = *cx;
    let blockers = &mut *cx.blockers;
    let new_noises = &mut *cx.new_noises;
    let flags = &mut *cx.flags;
    let takedowns = &mut *cx.takedowns;
    let booms = &mut *cx.booms;
    let weapon_drops = &mut *cx.weapon_drops;
    let gibs = &mut *cx.gibs;
    let snap_of = |b: usize| pawns.iter().find(|p| p.blocker == b);
    let cls = lvl.actors[npc.actor].class.as_str();
    // MIB / WIB / Anna / Gunther: SpawnCarcass explodes them unless they're stunned (knocked
    // out bodies stay): 100 damage over 256, LoudNoise, explosions, scorch, rock and flesh chips.
    let self_destruct = crate::pawnclass::explodes_on_death(cls) && !(knocked_out || stunned);
    if self_destruct {
        // Agents and augmented bosses blow themselves up: heard right across the map, a scorch on the floor under
        // them (as big as the blast allows), and their remains thrown about by the gib code below.
        // uc: MIB.Explode
        // uc: WIB.Explode
        // uc: AnnaNavarre.Explode
        // uc: GuntherHermann.Explode
        new_noises.push(Noise {
            pos: center,
            volume: 1.0,
            radius: 256.0 * 16.0,
            maker: Some(Target::Pawn(npc.blocker)),
            instigator: Some(Target::Pawn(npc.blocker)),
            kind: NoiseKind::Loud,
        });
        let floor = center - DVec3::Z * npc.params.height;
        crate::impacts::mark(floor + DVec3::Z, DVec3::Z, "DeusExItems.Skins.FlatFXTex38", 3.0);
        crate::sound::play("DeusExSounds.Generic.LargeExplosion1", center, 1.0, 256.0 * 16.0, 1.0);
        booms.0.push(crate::explosion::Boom { world: true,
            pos: center,
            damage: 100.0,
            radius: 256.0,
            damage_type: "Exploded",
            from: Some(npc.blocker),
            rings: false,
            fireball: true,
            fx: 0,
        });
    }
    // Robots blow up (Robot.Explode: HurtRadius(0.5 r, 8 r) with r = (radius + height) / 2);
    // anyone else killed by an explosion is gibbed (Health < -100).
    // The Nameless Mod's Legendary Messy: the kill leaves Health at -200 (gibbed).
    let messy = crate::legendary::on() && crate::legendary::messy_kill(npc.blocker, center);
    if npc.hp_body.robot || h.damage_type == "Exploded" || self_destruct || messy {
        let r = (npc.params.radius + npc.params.height) / 2.0;
        if npc.hp_body.robot {
            // Robot.Explode: explosionSound (volume 2) and a large explosion, out to r x 32.
            let rr = (r * 32.0) as f32;
            if let Some(snd) = crate::sound::prop(
                &lvl.actors[npc.actor].props,
                "explosionSound",
            ) {
                crate::sound::play(&snd, center, 2.0, rr, 1.0);
            }
            crate::sound::play(
                if r < 48.0 {
                    "DeusExSounds.Generic.LargeExplosion1"
                } else {
                    "DeusExSounds.Generic.LargeExplosion2"
                },
                center,
                1.0,
                rr,
                1.0,
            );
            booms.0.push(crate::explosion::Boom { world: true,
                pos: center,
                damage: (0.5 * r) as f32,
                radius: 8.0 * r,
                damage_type: "Exploded",
                from: None,
                rings: false,
                fireball: true,
                fx: 0,
            });
        }
        gibs.0.push((
            center,
            npc.params.radius,
            npc.params.height,
            npc.hp_body.robot,
        ));
        // Setting FixGibLoot: what a gibbed person carried is
        // thrown out with the chunks instead of destroyed (not robots or animals).
        if setting!("FixGibLoot") > 0.5 && !npc.hp_body.robot && !npc.animal {
            for (k, w) in npc.arsenal.iter().enumerate() {
                let a = npc.yaw + k as f64 * 2.4;
                weapon_drops.0.push((
                    w.class.clone(),
                    center + DVec3::new(a.cos(), a.sin(), 0.0) * (npc.params.radius * 0.8),
                ));
            }
            npc.arsenal.clear();
            npc.weapon = None;
        }
        takedowns.log.push(Takedown {
            alliance: npc.alliance.clone(),
            name: lvl.actors[npc.actor].name.clone(),
            class: lvl.actors[npc.actor].class.clone(),
            lethal: true,
            by_player: h.attacker.is_none(),
            damage_type: h.damage_type,
        });
        crate::missions::tnm_kill(h.attacker.is_none(), &lvl.actors[npc.actor].class, actor_tag(&lvl.actors[npc.actor]), false);
        let firewall = matches!(find(&lvl.actors[npc.actor].props, "bFirewall"), Some(Value::Bool(true)));
        crate::tnmach::pawn_died(&lvl.actors[npc.actor].class, h.attacker.is_none(), false, h.damage_type, lvl.mission_number(), firewall, true, &flags.0);
        crate::achievements::takedown(h.attacker.is_none(), &lvl.actors[npc.actor].class, &npc.bind_name, npc.blocker, h.damage_type == "Exploded");
        if h.attacker.is_none() && !knocked_out && crate::legendary::on() {
            crate::legendary::note_kill(&crate::legendary::held_class());
        }
        crate::netplay::credit_pawn_kill(h.attacker);
        if h.attacker.is_none() {
            crate::scripts::vitals::felled();
        }
        if npc.important && !npc.bind_name.is_empty() {
            flags.0.set_bool(&format!("{}_Dead", npc.bind_name), true);
        }
        // Multiplayer: the joiners' copy comes apart the same way (chunks, a robot's or MIB's blast).
        let boom = if npc.hp_body.robot { 8.0 * r } else if self_destruct { 256.0 } else { 0.0 };
        crate::netplay::pawn_gibbed(npc.actor, center, npc.params.radius, npc.params.height, npc.hp_body.robot, boom);
        npc.state = NpcState::Dead;
        npc.weapon_drawn = false;
        npc.carried = true; // gone: nothing left to search or carry
        npc.searched = true;
        blockers.list[npc.blocker].radius = 0.0;
        blockers.list[npc.blocker].height = 0.0;
        deco.body.physics = imsim_core::body::BodyPhysics::None;
        println!(
            "PAWN {} {} ({})",
            lvl.actors[npc.actor].name,
            if npc.hp_body.robot {
                "destroyed"
            } else {
                "gibbed"
            },
            h.damage_type
        );
        return;
    }
    // Animals can't be knocked out: a baton or tranquilizer dart kills them. In water nobody is
    // only unconscious (DeusExCarcass: "you will die in water every time").
    let in_water = crate::actors::water_at(lvl, me_center_of(blockers, npc.blocker)).is_some();
    // Optional Fixes: dying while on fire is burning to death, not falling unconscious (Died: ExtinguishFire, bStunned
    // cleared).
    let burning = npc.on_fire.is_some() && crate::optfixes::fixes();
    let knocked_out = knocked_out && !npc.animal && !in_water && !burning;
    if in_water && !npc.hp_body.robot {
        if let Some(Value::Path(c)) = find(&lvl.actors[npc.actor].props, "CarcassType") {
            npc.water_carcass = Some((c.rsplit('.').next().unwrap_or("").to_string(), 1.5));
        }
    }
    npc.state = NpcState::Dead;
    npc.knocked_out = knocked_out;
    // Multiplayer: the joiners' copy falls the same way (netplay; ai::puppet_step there).
    crate::netplay::pawn_died(npc.actor, h.hit_loc, h.attacker_pos, h.damage, deco.body.velocity);
    // A rebuilt body goes limp at once (ragdoll.rs), pushed by the blow and carried by its run.
    crate::ragdoll::request(crate::ragdoll::Death {
        blocker: npc.blocker,
        hit: h.hit_loc,
        from: h.attacker_pos,
        damage: h.damage,
        vel: deco.body.velocity,
        limp: knocked_out || h.damage_type == "Exploded",
    });
    // Dismemberment: a killing blow heavy enough takes off what it hit (dismember.rs).
    if !knocked_out && !npc.hp_body.robot {
        crate::dismember::death_blow(npc.blocker, h.hit_loc, h.hit_loc - h.attacker_pos, h.damage, h.damage_type);
    }
    npc.weapon_drawn = false;
    // (An overhaul may have the dying let go of what they held.)
    if their!("bDropWeaponsOnDeath") && !npc.hp_body.robot && !npc.animal {
        if let Some(w) = npc.weapon.take() {
            let fw = DVec3::new(npc.yaw.cos(), npc.yaw.sin(), 0.0);
            cx.weapon_drops.0.push((w.class.clone(), center + fw * (npc.params.radius * 0.8)));
            npc.arsenal.retain(|x| x.class != w.class);
            npc.dropped.push(w.class.clone());
        }
    }
    // DeusExCarcass.InitFor: the body alerts others only if dead (not unconscious), not a robot.
    npc.killer_alliance = match h.attacker {
        None => "Player".to_string(),
        Some(b) => snap_of(b).map(|p| p.alliance.clone()).unwrap_or_default(),
    };
    npc.killer_bind = match h.attacker {
        None => "JCDenton".to_string(),
        Some(b) => snap_of(b).map(|p| p.bind.clone()).unwrap_or_default(),
    };
    npc.emit_carcass = !knocked_out && !npc.hp_body.robot;
    npc.alert = None;
    // ScriptedPawn.Died: important characters leave <BindName>_Dead (and _Unconscious if
    // knocked out) flags that never expire.
    if npc.important && !npc.bind_name.is_empty() {
        flags.0.set_bool(&format!("{}_Dead", npc.bind_name), true);
        if knocked_out {
            flags
                .0
                .set_bool(&format!("{}_Unconscious", npc.bind_name), true);
        }
    }
    takedowns.log.push(Takedown {
        alliance: npc.alliance.clone(),
        name: lvl.actors[npc.actor].name.clone(),
        class: lvl.actors[npc.actor].class.clone(),
        lethal: !knocked_out,
        by_player: h.attacker.is_none(),
        damage_type: h.damage_type,
    });
    crate::missions::tnm_kill(h.attacker.is_none(), &lvl.actors[npc.actor].class, actor_tag(&lvl.actors[npc.actor]), knocked_out);
    let firewall = matches!(find(&lvl.actors[npc.actor].props, "bFirewall"), Some(Value::Bool(true)));
    crate::tnmach::pawn_died(&lvl.actors[npc.actor].class, h.attacker.is_none(), knocked_out, h.damage_type, lvl.mission_number(), firewall, false, &flags.0);
    crate::achievements::takedown(h.attacker.is_none(), &lvl.actors[npc.actor].class, &npc.bind_name, npc.blocker, h.damage_type == "Exploded");
    if h.attacker.is_none() {
        crate::scripts::vitals::felled();
    }
    crate::netplay::credit_pawn_kill(h.attacker);
    blockers.list[npc.blocker].radius = 0.0;
    blockers.list[npc.blocker].height = 0.0;
    deco.body.physics = imsim_core::body::BodyPhysics::None;
    let ma = &lvl.mesh_actors[an.mesh_actor];
    if let Some(anim) = &ma.anim {
        let name = if npc.sitting {
            "DeathFront"
        } else if fall_back {
            "DeathBack"
        } else {
            "DeathFront"
        };
        an.clip = Clip::named(&anim.mesh, name, false);
        an.time = 0.0;
        if let Some(c) = an.clip.as_ref() {
            npc.death_slide = match npc.creature {
                Some(k @ (Creature::Karkian | Creature::Gray)) => creature_death_slide(npc, k, c, name == "DeathBack"),
                _ if !npc.hp_body.robot && !npc.animal => death_slide(npc, c, name == "DeathBack"),
                _ => None,
            };
        }
        // Animal.bPlayDying False (rats, birds...): no death animation; the carcass appears at once.
        if an.clip.is_none() {
            if let Some(Value::Path(c)) =
                find(&lvl.actors[npc.actor].props, "CarcassType")
            {
                npc.swap_carcass =
                    Some(c.rsplit('.').next().unwrap_or("").to_string());
            }
        }
    }
    println!(
        "PAWN {} {} ({})",
        lvl.actors[npc.actor].name,
        if knocked_out { "knocked out" } else { "killed" },
        h.damage_type
    );
    // PlayDying: no scream when stunned ('Stunned' / 'KnockedOut' / poison): Male- / FemaleUnconscious, and no
    // noise for anyone to hear.
    if matches!(h.damage_type, "Stunned" | "KnockedOut" | "Poison" | "PoisonEffect") {
        let female = matches!(find(&lvl.actors[npc.actor].props, "bIsFemale"), Some(Value::Bool(true)));
        crate::sound::play_owned(
            crate::sound::npc_owner(npc.blocker),
            crate::sound::slot::PAIN,
            if female { "DeusExSounds.Player.FemaleUnconscious" } else { "DeusExSounds.Player.MaleUnconscious" },
            Some(center),
            crate::sound::fprop(&lvl.actors[npc.actor].props, "TransientSoundVolume", 1.0),
            0.0,
            crate::sound::random_pitch(),
        );
        return;
    }
    // PlayDyingSound: the Die cry, a LoudNoise and a Distress call (bEmitDistress; friends only answer it if this
    // pawn had an enemy it had seen, so a silent takedown from behind stays silent).
    if let Some(snd) = voice(&lvl.actors[npc.actor], "Die") {
        crate::sound::play_owned(
            crate::sound::npc_owner(npc.blocker),
            crate::sound::slot::PAIN,
            &snd,
            Some(center),
            crate::sound::fprop(
                &lvl.actors[npc.actor].props,
                "TransientSoundVolume",
                1.0,
            ),
            0.0,
            crate::sound::random_pitch(),
        );
    }
    let me = Some(Target::Pawn(npc.blocker));
    new_noises.push(Noise {
        pos: center,
        volume: 1.0,
        radius: 800.0,
        maker: me,
        instigator: me,
        kind: NoiseKind::Loud,
    });
    if !matches!(find(&lvl.actors[npc.actor].props, "bEmitDistress"), Some(Value::Bool(false))) {
        new_noises.push(Noise {
            pos: center,
            volume: 1.0,
            radius: 800.0,
            maker: me,
            instigator: me,
            kind: NoiseKind::Distress,
        });
    }
}

/// A hit the pawn lived through: catching fire, bleeding, poison, the pain / stun reaction and what it makes of who
/// did it (ReactToInjury).
/// uc: ScriptedPawn.ReactToInjury, ScriptedPawn.GotoDisabledState, ScriptedPawn.TakeHit, ScriptedPawn.PlayTakeHitSound, ScriptedPawn.PlayTakingHit, ScriptedPawn.CatchFire, ScriptedPawn.StartPoison, ScriptedPawn.ShouldReactToInjuryType, ScriptedPawn.Attacking.ReactToInjury, ScriptedPawn.Fleeing.ReactToInjury, ScriptedPawn.Burning.ReactToInjury, ScriptedPawn.RubbingEyes.ReactToInjury, ScriptedPawn.Stunned.ReactToInjury, ScriptedPawn.TakingHit.TakeDamage
#[allow(clippy::too_many_arguments)]
pub(super) fn pawn_hurt(npc: &mut Npc, an: &mut Animated, aff: &mut Afflictions, h: &crate::damage::PawnHit, hit: crate::damage::HitLoc, pain: bool, stunned: bool, center: DVec3, cx: &mut HitCx) {
    let HitCx { lvl, pawns, .. } = *cx;
    let (player_center, now) = (cx.player_center, cx.now);
    let blockers = &mut *cx.blockers;
    let new_noises = &mut *cx.new_noises;
    let drips = &mut *cx.drips;
    let snap_of = |b: usize| pawns.iter().find(|p| p.blocker == b);
    let snap_of_hostile = |npc: &Npc, t: Target| -> bool {
        match t {
            Target::Player => npc.hates("Player"),
            Target::Pawn(b) => snap_of(b).is_some_and(|p| npc.hates(&p.alliance) || p.alliances.hostile_to(&npc.alliance)),
        }
    };
    // TakeDamage: 'Flamed' sets a pawn alight (CatchFire), robots excepted.
    if h.damage_type == "Flamed"
        && npc.on_fire.is_none()
        && npc.burn_period > 0.0
        && !npc.hp_body.robot
    {
        npc.on_fire = Some(0.0);
        npc.burn_tick = 0.0;
        println!("PAWN {} caught fire", lvl.actors[npc.actor].name);
    }
    // perk Open Wounds: the player's throwing knives open a wound that bleeds for ten seconds, an eighth of the blow a
    // second; each time a few drops fall.
    if crate::perks::take_bleed(npc.blocker, h.damage) {
        aff.bleed_counter = 10;
        aff.bleed_timer = 0.0;
        aff.bleed_damage = (h.damage / 8.0).ceil();
    }
    if h.damage_type == "BleedEffect" && npc.can_bleed {
        for i in 0..10u32 {
            if (npc.blocker as u32 * 31 + i * 17 + aff.bleed_counter * 7).is_multiple_of(2) {
                drips.0.push(center + DVec3::Z * npc.params.height * 0.3);
            }
        }
    }
    if h.damage_type == "Poison" {
        // StartPoison: eight more doses, two seconds apart.
        aff.poison_counter = 8;
        aff.poison_timer = 0.0;
        aff.poison_damage = aff.poison_damage.max(h.damage);
        aff.poisoner = h.attacker;
    }
    println!(
        "PAWN {} hurt {:?} pain={} stunned={} health={:.0} parts={:?}",
        lvl.actors[npc.actor].name,
        hit,
        pain,
        stunned,
        npc.hp_body.health,
        npc.hp_body.parts
    );
    // PlayTakeHitSound: HitSound1 up to 30 damage, HitSound2 above, at most every 0.25 s; the cry
    // of pain is a Distress call.
    {
        let props = &lvl.actors[npc.actor].props;
        let which = if h.damage <= 30.0 {
            "HitSound1"
        } else {
            "HitSound2"
        };
        // The Nameless Mod's LookAtThisDood cheat: TNMPawn.PlayTakeHitSound plays its bruhSound instead (volume 3).
        // uc: TNMPawn.PlayTakeHitSound
        let snd = if crate::tnmcheats::bruh() { Some("TNM.BruhSound".to_string()) } else { voice(&lvl.actors[npc.actor], which) };
        if let Some(snd) = snd {
            let vol = crate::sound::fprop(props, "TransientSoundVolume", 1.0)
                .max(2.0);
            crate::sound::play_req(crate::sound::Req {
                sound: snd,
                pos: Some(center),
                volume: vol,
                radius: 0.0,
                pitch: crate::sound::random_pitch(),
                owner: crate::sound::npc_owner(npc.blocker),
                slot: crate::sound::slot::PAIN,
                no_override: false,
                min_gap: 0.25,
            });
        }
    }
    let me = Some(Target::Pawn(npc.blocker));
    new_noises.push(Noise {
        pos: center,
        volume: 1.0,
        radius: 800.0,
        maker: me,
        instigator: me,
        kind: NoiseKind::Distress,
    });
    // RubbingEyes / Stunned.ReactToInjury: gas and the prod are shrugged off (a second prod doesn't re-stun);
    // anything else goes to Global.ReactToInjury, whose GotoDisabledState -> TakeHit(HITLOC_None) ends the state
    // (GotoNextState). Those states and Burning call TakeDamageBase without bPlayAnim: no hit animation.
    let disabled = matches!(npc.state, NpcState::RubbingEyes(_) | NpcState::Stunned(_));
    let shrugged = disabled && matches!(h.damage_type, "TearGas" | "HalonGas" | "Stunned");
    let pain = pain && !disabled && !matches!(npc.state, NpcState::Burning);
    let stunned = stunned && !disabled;
    if disabled && !shrugged {
        npc.state = NpcState::Idle;
        npc.anim = "";
    }
    if !shrugged {
        // ReactToInjury: IncreaseAgitation toward the attacker's alliance (members of the own alliance
        // never count), then SetEnemy only succeeds if that alliance is now hostile. Friendly fire just
        // hurts.
        let (who, alliance) = match h.attacker {
            None => (Target::Player, "Player".to_string()),
            Some(b) => (
                Target::Pawn(b),
                snap_of(b).map(|p| p.alliance.clone()).unwrap_or_default(),
            ),
        };
        // ShouldReactToInjuryType: bHate/bFearInjury for direct harm, bHate/bFearIndirectInjury for
        // gas, blasts and the like; fear of being hurt is IncreaseFear(instigator, 2.0).
        let hate_this = imsim_core::reactions::reacts_to_injury(
            h.damage_type,
            npc.hate_injury,
            npc.hate_indirect_injury,
        );
        let fear_this = imsim_core::reactions::reacts_to_injury(
            h.damage_type,
            npc.fear_injury,
            npc.fear_indirect_injury,
        );
        if hate_this {
            npc.alliances.provoke(&alliance, None);
        }
        if fear_this {
            npc.fear.increase(2.0, 0.0);
        }
        let made_enemy = npc.alliances.hostile_to(&alliance)
            || (who != Target::Player && snap_of_hostile(npc, who));
        if made_enemy {
            npc.target = Some(who);
            npc.last_pos = target_pos(who, player_center, &blockers.list);
            npc.last_seen = now;
            npc.route = None;
        } else if fear_this && npc.fear.fearful() {
            // SetEnemy(instigatedBy, , true); SetNextState('Fleeing'): runs once the hit plays out.
            npc.target = Some(who);
            npc.last_pos = target_pos(who, player_center, &blockers.list);
            npc.last_seen = now;
            npc.fear_flee = true;
            if !matches!(npc.state, NpcState::Fleeing) {
                npc.state = NpcState::Fleeing;
                npc.route = None;
                npc.flee_dest = None;
            }
        }
        if npc.sitting && (stunned || pain) {
            npc.sitting = false;
            npc.seat = None;
            if let Some(b) = npc.body.as_mut() {
                b.physics = Physics::Falling;
            }
        }
        if stunned && !npc.hp_body.robot && !crate::pawnclass::no_disabled_states(&lvl.actors[npc.actor].class) {
            npc.state = NpcState::Stunned(FIST_STUN.with(|c| c.get()).unwrap_or(15.0));
            npc.weapon_drawn = false;
            npc.anim = "";
        } else if pain {
            if let Some(name) = hit.anim() {
                let ma = &lvl.mesh_actors[an.mesh_actor];
                if let Some(c) = ma
                    .anim
                    .as_ref()
                    .and_then(|a| Clip::named(&a.mesh, name, false))
                {
                    let dur =
                        (c.frames as f32 - 1.0).max(1.0) / c.rate.max(1.0) + 0.1;
                    an.clip = Some(c);
                    npc.anim = name;
                    npc.state = NpcState::TakingHit(dur);
                    // perk Weak Points: sooner with a hand-to-hand weapon in the player's hand
                    // (Grays and Karkians are slower to flinch there, so they keep 2).
                    let tough = matches!(
                        crate::tnmpawn::kind(lvl.actors[npc.actor].class.as_str()),
                        "Gray" | "Karkian" | "KarkianBaby"
                    );
                    npc.take_hit_timer = crate::perks::flinch_time()
                        .filter(|_| !tough)
                        .unwrap_or(2.0);
                }
            }
        } else if matches!(npc.state, NpcState::Idle | NpcState::Seeking)
            && made_enemy
        {
            let (t, pos, seen) = (
                npc.target.unwrap_or(Target::Player),
                npc.last_pos,
                npc.last_seen,
            );
            npc.begin_attack(t, pos, seen);
        }
    }
}
