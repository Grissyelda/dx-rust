//! Which animation a pawn plays, and how fast.

use super::*;

/// Play `name` (or `fallback` if the mesh lacks it) looping at `mult` times its rate.
pub(super) fn set_anim(
    an: &mut Animated,
    level: &LevelRes,
    npc: &mut Npc,
    name: &'static str,
    fallback: &'static str,
    mult: f32,
) {
    let ma = &level.0.mesh_actors[an.mesh_actor];
    let Some(anim) = &ma.anim else { return };
    let Some(n) = [name, fallback].into_iter().find(|n| {
        !n.is_empty()
            && anim
                .mesh
                .seqs
                .iter()
                .any(|s| s.name.eq_ignore_ascii_case(n))
    }) else {
        return;
    };
    if npc.anim == n {
        return;
    }
    if let Some(mut c) = Clip::named(&anim.mesh, n, true) {
        c.rate *= mult;
        an.clip = Some(c);
        npc.anim = n;
    }
}

/// The pawn's animation for its state and movement (the Play* / TweenTo* functions).
/// uc: ScriptedPawn.PlayWalking, ScriptedPawn.PlayRunning, ScriptedPawn.PlayRunningAndFiring, ScriptedPawn.PlayWaiting, ScriptedPawn.PlaySitting, ScriptedPawn.PlayCowering, ScriptedPawn.PlayPanicRunning, ScriptedPawn.PlayStunned, ScriptedPawn.PlayRubbingEyes, ScriptedPawn.PlayReload, ScriptedPawn.TweenToWalking, ScriptedPawn.TweenToRunning
#[allow(clippy::too_many_arguments)]
pub(super) fn animate_pawn(
    npc: &mut Npc,
    an: &mut Animated,
    level: &LevelRes,
    pose: &Option<String>,
    firing: bool,
    running: bool,
    speed: f64,
    dt: f32,
) {
    // Animation (DXVIEW_POSE=<sequence> forces one pose on every pawn, for visual checks).
    if let Some(pose) = pose {
        let name: &'static str = Box::leak(pose.clone().into_boxed_str());
        if npc.anim != pose.as_str() {
            set_anim(an, level, npc, name, "", 1.0);
        }
        return;
    }
    if matches!(npc.state, NpcState::TakingHit(_)) {
        return;
    }
    // In the air (knocked off its feet, walked off a ledge): the jump pose until it lands.
    // uc: ScriptedPawn.PlayFalling
    if npc.state != NpcState::Dead
        && !npc.sitting
        // (not the moment's drop off a stair step)
        && npc.body.as_ref().is_some_and(|b| b.physics == imsim_core::movement::Physics::Falling && (b.velocity.z < -250.0 || b.velocity.z > 60.0))
    {
        set_anim(an, level, npc, "Jump", "BreatheLight", 1.0);
        return;
    }
    if let Some(m) = npc.meal.as_ref().filter(|_| npc.state == NpcState::Idle) {
        if let Some(seq) = m.phase.anim() {
            set_anim(an, level, npc, seq, "BreatheLight", 1.0);
            return;
        }
    }
    if let Some(a) = npc.script_loop.filter(|_| npc.state != NpcState::Dead) {
        set_anim(an, level, npc, a, "BreatheLight", 1.0);
        return;
    }
    // Smarter AI: a grenade throw's Attack swing plays out.
    if npc.anim == "NadeThrow" && npc.state == NpcState::Attacking {
        return;
    }
    if matches!(npc.state, NpcState::Stunned(_)) {
        if npc.hp_body.robot {
            set_anim(an, level, npc, "Disabled1", "Still", 1.0);
            return;
        }
        set_anim(an, level, npc, "Shocked", "BreatheLight", 1.0);
        return;
    }
    if let NpcState::RubbingEyes(t) = npc.state {
        let starting =
            npc.anim == "RubEyesStart" && an.clip.as_ref().map(|c| !c.done()).unwrap_or(false);
        if !starting && t > 0.0 {
            set_anim(an, level, npc, "RubEyes", "BreatheLight", 1.0);
        }
        return;
    }
    // Optional Fixes: Jaime and the WIB have no *2H sequences (JaimeReyes / WIB.HasTwoHandedWeapon False).
    let two = npc.two_handed() && !crate::optfixes::no_two_handed(&level.0.actors[npc.actor].class);
    let melee_w = npc.weapon.as_ref().is_some_and(|w| w.hand_to_hand);
    // Pawns run normally with a knife (PlayRunningAndFiring with bHandToHand).
    let firing = firing && !(melee_w && speed > 20.0);
    let (walk_m, run_m) = (npc.walk_anim_mult, npc.run_anim_mult);
    if npc.sitting {
        set_anim(an, level, npc, "SitBreathe", "BreatheLight", 1.0);
    } else if npc.orders == Orders::Dancing && npc.state == NpcState::Idle && speed < 10.0 {
        // uc: ScriptedPawn.PlayDancing (Dance at 0.9..1.1 of its speed; each dancer keeps its own)
        let rate = 0.9 + (npc.actor.wrapping_mul(2654435761) % 1000) as f32 / 5000.0;
        set_anim(an, level, npc, "Dance", "BreatheLight", rate);
    } else if npc.state == NpcState::Fleeing && npc.cower && npc.cower_move.is_none() {
        // PlayCowerBegin once (it drops into the crouch), then PlayCowering.
        // uc: ScriptedPawn.PlayCowerBegin
        // uc: ScriptedPawn.PlayCowering
        let begin_len = an.clip.as_ref().filter(|_| npc.anim == "CowerBegin").map(|c| c.frames as f32 / c.rate.max(1.0));
        if !npc.cower_begun {
            npc.cower_begun = true;
            npc.cower_since = 0.0;
            set_anim(an, level, npc, "CowerBegin", "CowerStill", 1.0);
        } else if npc.anim == "CowerBegin" && begin_len.is_some_and(|l| npc.cower_since < l) {
            npc.cower_since += dt;
        } else {
            set_anim(an, level, npc, "CowerStill", "BreatheLight", 1.0);
        }
    } else if npc.state == NpcState::Burning {
        // PlayPanicRunning.
        set_anim(an, level, npc, "Panic", "Run", run_m);
    } else if speed > 20.0 && running && firing && !melee_w && strafing_sideways(npc) {
        // PlayRunningAndFiring: running more sideways than forward to the enemy (|dot| < 0.707) strafes.
        set_anim(an, level, npc, if two { "Strafe2H" } else { "Strafe" }, if two { "RunShoot2H" } else { "RunShoot" }, run_m);
    } else if speed > 20.0 {
        match (running, firing, two) {
            (true, true, true) => set_anim(an, level, npc, "RunShoot2H", "Run", run_m),
            (true, true, false) => set_anim(an, level, npc, "RunShoot", "Run", run_m),
            (true, false, true) => set_anim(an, level, npc, "RunShoot2H", "Run", run_m),
            (true, false, false) => set_anim(an, level, npc, "Run", "Walk", run_m),
            (false, _, true) => set_anim(an, level, npc, "Walk2H", "Walk", walk_m),
            (false, _, false) => set_anim(an, level, npc, "Walk", "", walk_m),
        }
    } else if firing && npc.reload_timer > 0.0 {
        // TweenToShoot while the weapon reloads plays the looping Reload instead.
        set_anim(an, level, npc, "Reload", "BreatheLight", 1.0);
    } else if firing {
        shoot_anim(npc, an, &level.0, melee_w, two);
    } else {
        idle_anim(npc, an, level, two, dt);
    }
}

/// Whether a pawn in a fight is moving more across than toward / away from the way it faces (it faces its enemy
/// while strafing).
/// uc: ScriptedPawn.PlayRunningAndFiring
pub(super) fn strafing_sideways(npc: &Npc) -> bool {
    let Some(b) = npc.body.as_ref() else { return false };
    let v = DVec3::new(b.velocity.x, b.velocity.y, 0.0).normalize_or_zero();
    npc.state == NpcState::Attacking && v.length_squared() > 0.5 && v.dot(DVec3::new(npc.yaw.cos(), npc.yaw.sin(), 0.0)).abs() < 0.707
}

/// PlayShoot / TweenToShoot: once per shot, and the aim held (the Shoot sequence's first frame) between shots.
/// uc: ScriptedPawn.PlayShoot, ScriptedPawn.TweenToShoot, ScriptedPawn.PlayAttack, ScriptedPawn.TweenToAttack, ScriptedPawn.PlayCrouchShoot, ScriptedPawn.TweenToCrouchShoot
pub(super) fn shoot_anim(npc: &mut Npc, an: &mut Animated, lvl: &dx_level::Level, melee_w: bool, two: bool) {
    // In a fight the pawn never drops back to its idle pose: PlayShoot once per shot, and between shots it
    // holds the aim (TweenToShoot: the Shoot sequence's first frame).
    let name = if melee_w {
        "Attack"
    } else if npc.crouching {
        "CrouchShoot"
    } else if let Some(n) = crate::pawnclass::shoot_anim(&lvl.actors[npc.actor].class) {
        n
    } else if two {
        "Shoot2H"
    } else {
        "Shoot"
    };
    let ma = &lvl.mesh_actors[an.mesh_actor];
    let mesh = ma.anim.as_ref().map(|a| a.mesh.clone());
    if let Some(mesh) = mesh {
        let have = |n: &str| mesh.seqs.iter().any(|s| s.name.eq_ignore_ascii_case(n));
        let name = if have(name) {
            name
        } else if melee_w && have("Shoot") {
            "Shoot"
        } else {
            name
        };
        if npc.just_fired {
            if let Some(c) = Clip::named(&mesh, name, false) {
                an.clip = Some(c);
                npc.anim = "ShootOnce";
            }
        } else {
            let playing = npc.anim == "ShootOnce"
                && an.clip.as_ref().map(|c| !c.done()).unwrap_or(false);
            if !playing && npc.anim != "Aim" {
                if let Some(mut c) = Clip::named(&mesh, name, false) {
                    c.rate = 0.0;
                    an.clip = Some(c);
                    npc.anim = "Aim";
                }
            }
        }
    }
}

/// Standing about: the breathing idle, and a speaking pawn's gestures (LoopBaseConvoAnim).
/// uc: ScriptedPawn.LoopBaseConvoAnim, ScriptedPawn.PlayWaiting
pub(super) fn idle_anim(npc: &mut Npc, an: &mut Animated, level: &LevelRes, two: bool, dt: f32) {
    let lvl = &level.0;
    // LoopBaseConvoAnim: a speaking pawn gestures now and then (every 2.5 s, 30%), at 0.35 rate.
    let gesturing =
        npc.anim == "Gesture" && an.clip.as_ref().is_some_and(|c| !c.done());
    if an.face.phoneme.is_some() && !gesturing {
        an.face.gesture_t += dt;
        if an.face.gesture_t > 2.5 {
            an.face.gesture_t = 0.0;
            let r = crate::sound::frand();
            let g = if r < 0.1 {
                Some("GestureLeft")
            } else if r < 0.2 {
                Some("GestureRight")
            } else if r < 0.3 {
                Some("GestureBoth")
            } else {
                None
            };
            let mesh = lvl.mesh_actors[an.mesh_actor]
                .anim
                .as_ref()
                .map(|a| a.mesh.clone());
            if let (Some(g), Some(mesh)) = (g, mesh) {
                if let Some(mut c) = Clip::named(&mesh, g, false) {
                    c.rate *= 0.35;
                    an.clip = Some(c);
                    npc.anim = "Gesture";
                }
            }
        }
    }
    let gesturing =
        npc.anim == "Gesture" && an.clip.as_ref().is_some_and(|c| !c.done());
    if !gesturing {
        set_anim(
            an,
            level,
            npc,
            if two {
                "BreatheLight2H"
            } else {
                "BreatheLight"
            },
            "BreatheLight",
            1.0,
        );
    }
}

pub(super) fn me_center_of(blockers: &Blockers, b: usize) -> DVec3 {
    blockers.list.get(b).map(|c| c.center).unwrap_or(DVec3::ZERO)
}
