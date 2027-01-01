//! The melee bash, with whatever is in hand.

use super::*;

/// Enhancement Melee Bash (setting MeleeBash): the Melee Bash key (F) with a firearm in hand strikes with it - a rifle's butt, a pistol's grip - a
/// short blunt blow handled like a hand-to-hand weapon's (melee_blow: pawns, decorations, breakable movers, birds),
/// the view model swung through a quick arc (no new art). Blunt like the baton: 'KnockedOut' damage, so a bash
/// can knock a guard out (the body's own multipliers apply: head, from behind). No weapon skill, the Combat
/// Strength aug counts as for melee weapons.
pub fn bash_on() -> bool {
    // (Modern deathmatch: the Enforcer's signature perk.)
    setting!("MeleeBash") > 0.5 || crate::dmchar::class_perk() == "enforcer"
}

/// The whole swing (seconds) and where in it the blow lands (fraction).
pub(super) const BASH_TIME: f32 = 0.5;

pub(super) const BASH_HIT: f32 = 0.36;

/// Reach (units; the baton's MaxRange is 80) and damage (one-handed / two-handed guns, Mass >= 30).
pub(super) const BASH_RANGE: f32 = 64.0;

pub(super) const BASH_DAMAGE: f32 = 5.0;

pub(super) const BASH_DAMAGE_2H: f32 = 8.0;

pub(super) static BASHING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// JC is bashing with his gun (the third-person body swings: mirror.rs).
pub fn bashing() -> bool {
    BASHING.load(std::sync::atomic::Ordering::Relaxed)
}

pub(super) fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The bash's arc at `t` seconds: (forward, toward the middle 0..1, up) in units, and the turn (yaw, pitch, roll in
/// radians, camera axes): pulled back and turned out a little, then the stock driven forward across the middle of the
/// view, then back to rest.
pub(super) fn bash_arc(t: f32) -> ([f32; 3], [f32; 3]) {
    let p = t / BASH_TIME;
    let wind = smoothstep(0.0, 0.26, p) * (1.0 - smoothstep(0.26, 0.38, p));
    let strike = smoothstep(0.24, 0.38, p) * (1.0 - smoothstep(0.5, 1.0, p));
    (
        [-4.0 * wind + 8.0 * strike, 0.55 * strike, 1.0 * strike - 0.5 * wind],
        [(10.0 * wind - 38.0 * strike).to_radians(), (-6.0 * wind + 14.0 * strike).to_radians(), (22.0 * strike).to_radians()],
    )
}

/// The Melee Bash key: a firearm (not a melee weapon, a grenade, a tool or an item) at rest, not scoped.
pub(super) fn bash_start(h: &mut Held, cx: &WeaponCx, keys: &ButtonInput<KeyCode>) {
    // (An overhaul's secondary item has the key once one is set aside: second.rs.)
    if !bash_on() || crate::second::get().is_some() || !keys.just_pressed(KeyCode::KeyF) || h.bash.is_some() {
        return;
    }
    if h.stats.item || h.stats.hand_to_hand || h.stats.class == "POVCorpse" || h.state != WState::Idle || cx.zoom.0.is_some() || h.using {
        return;
    }
    h.bash = Some(0.0);
    h.bash_hit = false;
    crate::sound::play_player("DeusExSounds.Weapons.BatonFire", 1.0, 1024.0);
}

/// The bash going on: its blow at BASH_HIT along the view (from the peek point leaning from cover in third person).
pub(super) fn bash_step(h: &mut Held, cx: &mut WeaponCx) {
    let Some(t) = h.bash.as_mut() else { return };
    *t += cx.dt;
    let t = *t;
    if !h.bash_hit && t >= BASH_TIME * BASH_HIT {
        h.bash_hit = true;
        let mut st = h.stats.clone();
        st.hand_to_hand = true;
        st.skill = 0.0;
        st.max_range = BASH_RANGE;
        st.hit_damage = if h.stats.mass >= 30.0 { BASH_DAMAGE_2H } else { BASH_DAMAGE };
        st.penetrating = false;
        st.snd.misc = [
            Some("DeusExSounds.Weapons.BatonHitFlesh".into()),
            Some("DeusExSounds.Weapons.BatonHitHard".into()),
            Some("DeusExSounds.Weapons.BatonHitSoft".into()),
        ];
        let eye = bevy_to_ue(cx.cam.translation.to_array());
        let eye = crate::thirdperson::shot_origin(DVec3::new(eye[0] as f64, eye[1] as f64, eye[2] as f64));
        let f = cx.cam.forward().as_vec3();
        let fw = DVec3::new(f.x as f64, f.z as f64, f.y as f64).normalize();
        let fw = crate::thirdperson::aim_dir(cx.level, eye, fw);
        let mut shot = ShotCx {
            level: cx.level,
            blockers: &cx.blockers.list,
            movers: &cx.mv.rt,
            player_at: cx.player.body.location,
            player_height: cx.player.params.height,
            pawn_hits: &mut cx.pawn_hits.0,
            deco_hits: &mut cx.deco_hits.0,
            blood: &mut cx.blood.0,
        };
        let (np, nd) = (shot.pawn_hits.len(), shot.deco_hits.len());
        melee_blow(&st, &mut shot, eye, fw, Some("KnockedOut"));
        // DXVIEW_BASHLOG: what the blow met.
        if env_on!("DXVIEW_BASHLOG") {
            let name = |b: usize| cx.level.actors[cx.blockers.list[b].actor].name.clone();
            let pawns: Vec<String> = shot.pawn_hits[np..].iter().map(|h| name(h.blocker)).collect();
            let decos: Vec<String> = shot.deco_hits[nd..].iter().map(|h| name(h.blocker)).collect();
            println!("BASH {} {} damage, pawns {pawns:?}, decorations {decos:?}", h.stats.class, st.hit_damage);
        }
    }
    if t >= BASH_TIME {
        h.bash = None;
    }
}

#[cfg(test)]
mod bash_tests {
    use super::*;

    /// The bash's arc starts and ends at rest and is driven forward (toward the middle) when the blow lands.
    #[test]
    fn bash_arc_rests_and_strikes() {
        let (o0, r0) = bash_arc(0.0);
        let (o1, r1) = bash_arc(BASH_TIME);
        for v in o0.iter().chain(&r0).chain(&o1).chain(&r1) {
            assert!(v.abs() < 1e-4, "{o0:?} {r0:?} {o1:?} {r1:?}");
        }
        let (o, r) = bash_arc(BASH_TIME * BASH_HIT);
        assert!(o[0] > 4.0 && o[1] > 0.3 && r[0] < -0.3, "{o:?} {r:?}");
    }
}
