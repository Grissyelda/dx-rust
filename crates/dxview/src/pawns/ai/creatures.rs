//! Robots' speech and smoke, and the special animals.

use super::*;

/// Pawns killed without a death animation (Animal.bPlayDying False): hide the pawn and drop its carcass mesh
/// (CarcassType's Mesh) where it was.
/// uc: ScriptedPawn.SpawnCarcass, Animal.PlayDying
#[allow(clippy::too_many_arguments)]
pub fn carcass_swap_system(
    mut commands: Commands,
    time: Res<Time>,
    level: Res<LevelRes>,
    mut q: Query<(&mut Npc, &Transform, &mut Visibility)>,
    blockers: Res<Blockers>,
    (mut assets, mut images, mut meshes, mut materials): (
        ResMut<RuntimeAssets>,
        ResMut<Assets<Image>>,
        ResMut<Assets<Mesh>>,
        ResMut<Assets<StandardMaterial>>,
    ),
) {
    let _prof = crate::prof::scope("ai::carcass_swap_system");
    let dt = time.delta_secs();
    for (mut npc, _tf, mut vis) in &mut q {
        if npc.carried {
            if let Some(e) = npc.float_body.take() {
                commands.entity(e).try_despawn();
            }
        }
        // DeusExCarcass in a water zone: Mesh3, the floating body, at the surface; still searchable.
        if let Some((class, t)) = npc.water_carcass.as_mut() {
            *t -= dt;
            if *t > 0.0 {
                continue;
            }
            let class = class.clone();
            npc.water_carcass = None;
            if npc.carried {
                continue;
            }
            let d = assets.classes.defaults(&class);
            let Some(Value::Path(mesh)) = find(&d, "Mesh3").cloned() else { continue };
            vis.set_if_neq(Visibility::Hidden);
            let mut at = npc.body.as_ref().map(|b| b.location).unwrap_or_else(|| blockers.list[npc.blocker].center);
            // Up to the surface.
            for _ in 0..64 {
                if crate::actors::water_at(&level.0, at + DVec3::new(0.0, 0.0, 4.0)).is_none() {
                    break;
                }
                at.z += 4.0;
            }
            let mut loose = crate::destruct::Loose::dropped(at, 4.0);
            loose.resting = true;
            loose.rot = [0.0, npc.yaw / std::f64::consts::TAU * 65536.0, 0.0];
            if let Some(e) = crate::destruct::spawn_loose(&mut commands, &mut assets, &mut images, &mut meshes, &mut materials, &level.0, &mesh, &d, crate::sound::fprop(&d, "DrawScale", 1.0), loose) {
                npc.float_body = Some(e);
            }
            continue;
        }
        let Some(class) = npc.swap_carcass.take() else {
            continue;
        };
        vis.set_if_neq(Visibility::Hidden);
        npc.carried = true;
        npc.searched = true;
        let at = blockers.list[npc.blocker].center;
        let d = assets.classes.defaults(&class);
        let Some(Value::Path(mesh)) = find(&d, "Mesh").cloned() else {
            continue;
        };
        let h = find(&d, "CollisionHeight")
            .and_then(|v| {
                if let Value::Float(f) = v {
                    Some(*f as f64)
                } else {
                    None
                }
            })
            .unwrap_or(4.0);
        let loose = crate::destruct::Loose::dropped(at, h);
        crate::destruct::spawn_loose(
            &mut commands,
            &mut assets,
            &mut images,
            &mut meshes,
            &mut materials,
            &level.0,
            &mesh,
            &d,
            crate::sound::fprop(&d, "DrawScale", 1.0),
            loose,
        );
    }
}

/// A robot's speech: the sounds its class names for each line.
/// uc: Robot.PlayIdleSound
/// uc: Robot.PlayScanningSound
/// uc: Robot.PlaySearchingSound
/// uc: Robot.PlayTargetAcquiredSound
/// uc: Robot.PlayTargetLostSound
/// uc: Robot.PlayGoingForAlarmSound
/// uc: Robot.PlayOutOfAmmoSound
/// uc: Robot.PlayCriticalDamageSound
/// uc: Robot.PlayAreaSecureSound
pub struct RobotSpeech {
    pub(super) searching: Option<String>,
    pub(super) scanning: Option<String>,
    pub(super) acquired: Option<String>,
    pub(super) lost: Option<String>,
    pub(super) out_of_ammo: Option<String>,
    pub(super) critical: Option<String>,
    pub(super) area_secure: Option<String>,
    pub(super) volume: f32,
}

impl RobotSpeech {
    pub(super) fn new(p: &[Property]) -> RobotSpeech {
        let path = |n: &str| match find(p, n) {
            Some(Value::Path(s)) if !s.is_empty() => Some(s.clone()),
            _ => None,
        };
        RobotSpeech {
            searching: path("SearchingSound"),
            scanning: path("SpeechScanning"),
            acquired: path("SpeechTargetAcquired"),
            lost: path("SpeechTargetLost"),
            out_of_ammo: path("SpeechOutOfAmmo"),
            critical: path("SpeechCriticalDamage"),
            area_secure: path("SpeechAreaSecure"),
            volume: fv(p, "TransientSoundVolume", 1.0),
        }
    }

    /// The sounds for a bark (scanning plays the searching beep and the spoken line together).
    pub(super) fn for_mode(&self, m: crate::consys::BarkMode) -> [Option<&str>; 2] {
        use crate::consys::BarkMode as B;
        let one = match m {
            B::Scanning => return [self.searching.as_deref(), self.scanning.as_deref()],
            B::TargetAcquired => &self.acquired,
            B::TargetLost => &self.lost,
            B::OutOfAmmo => &self.out_of_ammo,
            B::CriticalDamage => &self.critical,
            B::AreaSecure => &self.area_secure,
            _ => return [None, None],
        };
        [one.as_deref(), None]
    }
}

/// The particle stream on a robot hit by EMP: sparks thrown out with gravity while it still runs, or a slow plume
/// of smoke for six seconds once it shuts down. Both crackle as they spawn.
pub(super) fn robot_smoke(at: DVec3, blocker: usize, centre: DVec3, shut_down: bool) {
    crate::particles::add_generator(crate::particles::GenSpec {
        pos: at,
        dir: DVec3::Z,
        tex: if shut_down { "Effects.Smoke.SmokePuff1" } else { "Effects.Fire.SparkFX1" }.into(),
        draw_scale: if shut_down { 0.3 } else { 0.2 },
        check: 0.1,
        frequency: if shut_down { 0.3 } else { 0.2 },
        rise: if shut_down { 3.0 } else { 10.0 },
        eject: if shut_down { 10.0 } else { 100.0 },
        life: 4.0,
        random: !shut_down,
        follow: Some((blocker, at - centre)),
        gravity: !shut_down,
        lifespan: Some(if shut_down { 6.0 } else { 60.0 }),
        spawn_sound: Some("DeusExSounds.Generic.Spark2".into()),
    });
}

/// The creatures with their own cries (by mesh): what each says when idle, when looking round, when it spots
/// an enemy, and when badly hurt. The rest of the bark hooks say nothing for them.
/// uc: Karkian.PlayIdleSound
/// uc: Karkian.PlayScanningSound
/// uc: Karkian.PlayTargetAcquiredSound
/// uc: Karkian.PlayCriticalDamageSound
/// uc: Greasel.PlayIdleSound
/// uc: Greasel.PlayScanningSound
/// uc: Greasel.PlayTargetAcquiredSound
/// uc: Greasel.PlayCriticalDamageSound
/// uc: Gray.PlayIdleSound
/// uc: Gray.PlayScanningSound
/// uc: Gray.PlayTargetAcquiredSound
/// uc: Gray.PlayCriticalDamageSound
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Creature {
    Karkian,
    Greasel,
    Gray,
}

impl Creature {
    pub(super) fn of(p: &[Property]) -> Option<Creature> {
        let mesh = match find(p, "Mesh") {
            Some(Value::Path(m)) => m.to_ascii_lowercase(),
            _ => return None,
        };
        if mesh.contains("karkian") {
            Some(Creature::Karkian)
        } else if mesh.contains("greasel") {
            Some(Creature::Greasel)
        } else if mesh.ends_with(".gray") {
            Some(Creature::Gray)
        } else {
            None
        }
    }

    pub(super) fn cry(self, m: crate::consys::BarkMode, fleeing: bool) -> Option<&'static str> {
        use crate::consys::BarkMode as B;
        let pick = |a: &'static str, b: &'static str| if crate::sound::frand() < 0.5 { a } else { b };
        let (idle, idle2, alert, flee) = match self {
            Creature::Karkian => ("DeusExSounds.Animal.KarkianIdle", "DeusExSounds.Animal.KarkianIdle2", "DeusExSounds.Animal.KarkianAlert", "DeusExSounds.Animal.KarkianFlee"),
            Creature::Greasel => ("DeusExSounds.Animal.GreaselIdle", "DeusExSounds.Animal.GreaselIdle2", "DeusExSounds.Animal.GreaselAlert", "DeusExSounds.Animal.GreaselFlee"),
            Creature::Gray => ("DeusExSounds.Animal.GrayIdle", "DeusExSounds.Animal.GrayIdle2", "DeusExSounds.Animal.GrayAlert", "DeusExSounds.Animal.GrayFlee"),
        };
        match m {
            B::Idle => Some(pick(idle, idle2)),
            // Looking round: now and then a low call.
            B::Scanning => (crate::sound::frand() < 0.3).then(|| pick(idle, idle2)),
            // Spotting an enemy: the alert cry (deviation: the frightened one while it's running away).
            B::TargetAcquired => Some(if fleeing { flee } else { alert }),
            B::CriticalDamage => Some(flee),
            _ => None,
        }
    }
}

/// A pawn's pain / death cry (HitSound1, HitSound2, Die). Civilians and thugs set their voice at start: women
/// get the female cries, boys the child's, whatever their class defaults say (Female2's are the male ones).
/// uc: HumanCivilian.PostBeginPlay
/// uc: HumanThug.PostBeginPlay
pub(super) fn voice(a: &dx_level::actors::ActorInfo, which: &str) -> Option<String> {
    let civilian = crate::classtree::is_a(&a.class, "HumanCivilian");
    let thug = crate::classtree::is_a(&a.class, "HumanThug");
    if civilian || thug {
        let female = matches!(find(&a.props, "bIsFemale"), Some(Value::Bool(true)));
        let kind = if female {
            Some("Female")
        } else if civilian && crate::classtree::is_a(&a.class, "ChildMale") {
            Some("Child")
        } else {
            None
        };
        if let Some(k) = kind {
            let tail = match which {
                "HitSound1" => "PainMedium",
                "HitSound2" => "PainLarge",
                _ => "Death",
            };
            return Some(format!("DeusExSounds.Player.{k}{tail}"));
        }
    }
    crate::sound::prop(&a.props, which)
}

/// The two big creatures fall their own way. A Karkian rolls over sideways (to its left) whichever way it dies,
/// 1.2 radii, over the first 70% of the animation; a Gray pitches forward two radii (falling forward, over 70%) or
/// back 1.8 radii (falling back, over 65%).
/// uc: Karkian.ComputeFallDirection
/// uc: Gray.ComputeFallDirection
pub(super) fn creature_death_slide(npc: &Npc, kind: Creature, clip: &Clip, back: bool) -> Option<(DVec3, f32)> {
    if clip.rate <= 0.0 {
        return None;
    }
    let total = clip.frames as f32 / clip.rate;
    let fwd = DVec3::new(npc.yaw.cos(), npc.yaw.sin(), 0.0);
    let (dir, radii, frac) = match (kind, back) {
        (Creature::Karkian, _) => (DVec3::new(-fwd.y, fwd.x, 0.0), 1.2, 0.7),
        (Creature::Gray, false) => (fwd, 2.0, 0.7),
        (Creature::Gray, true) => (-fwd, 1.8, 0.65),
        _ => return None,
    };
    let stop = total * frac;
    (stop > 0.0).then(|| (dir * npc.params.radius * radii / stop as f64, stop))
}
