//! Test aids: screenshots, scripted walks and door runs.

use crate::*;

/// Developer aid: `DXVIEW_SHOT="out.png;x;y;z;yaw_deg;pitch_deg"` renders one frame and exits.
#[derive(Resource, Clone)]
pub(crate) struct ShotCfg {
    /// (path, position, yaw, pitch)
    pub(crate) views: Vec<(String, Vec3, f32, f32)>,
}

pub(crate) fn shot_cfg() -> Option<ShotCfg> {
    let v = env_val!("DXVIEW_SHOT").map(str::to_owned)?;
    let mut views = Vec::new();
    for one in v.split('|') {
        let p: Vec<&str> = one.split(';').collect();
        let f = |i: usize| p.get(i).and_then(|s| s.parse::<f32>().ok()).unwrap_or(0.0);
        views.push((
            p[0].to_string(),
            Vec3::new(f(1), f(2), f(3)),
            f(4).to_radians(),
            f(5).to_radians(),
        ));
    }
    Some(ShotCfg { views })
}

/// Developer aid: `DXVIEW_WALKTEST="ue_x;ue_y;ue_z;yaw_deg;seconds;out.png"` places the player (Unreal
/// coordinates, Unreal yaw), holds W for the given simulated time at a fixed 60 Hz, logs what moved,
/// saves a screenshot and exits. Used to test pushing and collision without a person at the keyboard.
#[derive(Resource)]
pub struct WalkTest {
    pub(crate) start: DVec3,
    pub(crate) yaw_deg: f32,
    pub(crate) secs: f64,
    pub(crate) out: String,
    pub(crate) t: f64,
    pub(crate) frame: u32,
    /// Frob (press E) when the walk ends, then let things run this many extra seconds before the screenshot.
    pub(crate) frob_then: f64,
    pub(crate) frobbed: bool,
    pub(crate) pitch_deg: f32,
    /// Hold crouch for the whole test (9th field "crouch").
    pub(crate) crouch: bool,
}

pub(crate) fn walk_test_cfg() -> Option<WalkTest> {
    let v = env_val!("DXVIEW_WALKTEST").map(str::to_owned)?;
    let p: Vec<&str> = v.split(';').collect();
    let f = |i: usize| p.get(i).and_then(|s| s.parse::<f64>().ok()).unwrap_or(0.0);
    Some(WalkTest {
        start: DVec3::new(f(0), f(1), f(2)),
        yaw_deg: f(3) as f32,
        secs: f(4),
        out: p.get(5).unwrap_or(&"walktest.png").to_string(),
        t: 0.0,
        frame: 0,
        frob_then: f(6),
        frobbed: false,
        pitch_deg: p.get(7).and_then(|x| x.parse().ok()).unwrap_or(-20.0),
        crouch: p.get(8) == Some(&"crouch"),
    })
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn walk_test_finish(
    mut commands: Commands,
    wt: Option<ResMut<WalkTest>>,
    mut exit: MessageWriter<AppExit>,
    decos: Query<&Deco>,
    player: Res<Player>,
    inv: Res<pickups::PlayerInventory>,
    ph: Res<ai::PlayerHealth>,
    npcs: Query<&ai::Npc>,
    level: Res<LevelRes>,
) {
    let Some(mut wt) = wt else { return };
    if wt.t < wt.secs + wt.frob_then {
        return;
    }
    wt.frame += 1;
    if wt.frame == 1 {
        let b = &player.body;
        println!(
            "WALKTEST player end {:.1} {:.1} {:.1} vel {:.1} health {:.0}",
            b.location.x,
            b.location.y,
            b.location.z,
            b.velocity.length(),
            ph.hp
        );
        for n in &npcs {
            if n.state != ai::NpcState::Idle {
                println!(
                    "WALKTEST npc {} ({}) state {:?} target {:?} weapon {:?}",
                    level.0.actors[n.actor].name,
                    n.alliance,
                    n.state,
                    n.target,
                    n.weapon.as_ref().map(|w| (&w.class, &w.third_mesh))
                );
            }
        }
        println!(
            "WALKTEST inventory: {:?} credits {}",
            inv.0
                .items
                .iter()
                .map(|i| (i.def.name.clone(), i.count))
                .collect::<Vec<_>>(),
            inv.0.credits
        );
        for d in &decos {
            let moved = (d.body.location - d.start).length();
            if moved > 0.5 {
                println!(
                    "WALKTEST moved {:.1} units: {} now at {:.1} {:.1} {:.1} yaw {}",
                    moved,
                    d.name,
                    d.body.location.x,
                    d.body.location.y,
                    d.body.location.z,
                    d.rotation[1]
                );
            }
        }
        commands
            .spawn(Screenshot::primary_window())
            .observe(save_to_disk(wt.out.clone()));
    }
    if wt.frame == 30 {
        exit.write(AppExit::Success);
    }
}

/// Developer aid: `DXVIEW_DOORTEST="MoverName;ue_x;ue_y;ue_z;ue_yaw_deg;pitch_deg;prefix"` puts a fly camera at the
/// given spot, screenshots, triggers the mover (ignoring locks), waits for it to finish, screenshots again, exits.
#[derive(Resource)]
pub struct DoorTest {
    pub(crate) mover: String,
    pub(crate) cam: DVec3,
    pub(crate) yaw: f32,
    pub(crate) pitch: f32,
    pub(crate) prefix: String,
    pub(crate) frame: u32,
    pub(crate) after: u32,
}

pub(crate) fn door_test_cfg() -> Option<DoorTest> {
    let v = env_val!("DXVIEW_DOORTEST").map(str::to_owned)?;
    let p: Vec<&str> = v.split(';').collect();
    let f = |i: usize| p.get(i).and_then(|s| s.parse::<f64>().ok()).unwrap_or(0.0);
    Some(DoorTest {
        mover: p[0].to_string(),
        cam: DVec3::new(f(1), f(2), f(3)),
        yaw: f(4) as f32,
        pitch: f(5) as f32,
        prefix: p.get(6).unwrap_or(&"doortest").to_string(),
        frame: 0,
        after: 0,
    })
}

pub(crate) fn door_test(
    mut commands: Commands,
    dt: Option<ResMut<DoorTest>>,
    level: Res<LevelRes>,
    mut mv: ResMut<movers::Movers>,
    mut player: ResMut<Player>,
    mut cam: Single<(&mut Transform, &mut FlyCam), Without<SkyCam>>,
    mut exit: MessageWriter<AppExit>,
) {
    let Some(mut t) = dt else { return };
    t.frame += 1;
    player.noclip = true;
    let c = ue_to_bevy([t.cam.x as f32, t.cam.y as f32, t.cam.z as f32]);
    cam.0.translation = Vec3::from(c);
    cam.1.yaw = (-t.yaw - 90.0).to_radians();
    cam.1.pitch = t.pitch.to_radians();
    let Some(i) = level.0.movers.iter().position(|m| m.name == t.mover) else {
        println!("DOORTEST no mover named {}", t.mover);
        exit.write(AppExit::Success);
        return;
    };
    if t.frame == 150 {
        commands
            .spawn(Screenshot::primary_window())
            .observe(save_to_disk(format!("{}_before.png", t.prefix)));
    }
    if t.frame == 160 {
        let info = &level.0.movers[i];
        movers::trigger(info, &mut mv.rt[i]);
        let tag = info.tag.clone();
        if !tag.is_empty() && tag != "DeusExMover" {
            for (j, other) in level.0.movers.iter().enumerate() {
                if j != i && other.tag == tag {
                    movers::trigger(other, &mut mv.rt[j]);
                }
            }
        }
        println!(
            "DOORTEST triggered {} ({}), key {} -> moving",
            info.name, info.tag, mv.rt[i].key_num
        );
    }
    if t.frame > 160 && !mv.rt[i].interpolating && t.after == 0 {
        t.after = t.frame;
        let r = &mv.rt[i];
        println!(
            "DOORTEST finished at {:.1} {:.1} {:.1} rot {:?}",
            r.location.x, r.location.y, r.location.z, r.rotation
        );
        commands
            .spawn(Screenshot::primary_window())
            .observe(save_to_disk(format!("{}_after.png", t.prefix)));
    }
    if t.after > 0 && t.frame > t.after + 20 {
        exit.write(AppExit::Success);
    }
}

pub(crate) fn shot_system(
    mut commands: Commands,
    cfg: Option<Res<ShotCfg>>,
    mut frame: Local<u32>,
    mut exit: MessageWriter<AppExit>,
    mut cam: Single<(&mut Transform, &mut FlyCam), Without<SkyCam>>,
) {
    let Some(cfg) = cfg else { return };
    *frame += 1;
    let n = cfg.views.len() as u32;
    let slot = (*frame).saturating_sub(40) / 40;
    let phase = (*frame).saturating_sub(40) % 40;
    if *frame >= 40 && slot < n {
        let (path, pos, yaw, pitch) = &cfg.views[slot as usize];
        cam.0.translation = *pos;
        cam.1.yaw = *yaw;
        cam.1.pitch = *pitch;
        cam.0.rotation = Quat::from_rotation_y(*yaw) * Quat::from_rotation_x(*pitch);
        if phase == 30 {
            commands
                .spawn(Screenshot::primary_window())
                .observe(save_to_disk(path.clone()));
        }
    }
    if *frame > 40 + 40 * n + 20 {
        exit.write(AppExit::Success);
    }
}

/// Developer aid: `DXVIEW_SHOT_TIMES="dir;t1,t2,..."` saves a screenshot at each of those seconds after start
/// (game time; real time with DXVIEW_SHOT_REAL=1) without touching the camera - for cut scenes - and exits after the last.
pub(crate) fn timed_shot_system(
    mut commands: Commands,
    time: Res<Time>,
    real: Res<Time<Real>>,
    mut done: Local<usize>,
    mut cfg: Local<Option<Option<(String, Vec<f32>)>>>,
    mut exit: MessageWriter<AppExit>,
) {
    let cfg = cfg.get_or_insert_with(|| {
        let v = env_val!("DXVIEW_SHOT_TIMES").map(str::to_owned)?;
        let (dir, ts) = v.split_once(';')?;
        Some((dir.to_string(), ts.split(',').filter_map(|t| t.trim().parse().ok()).collect()))
    });
    let Some((dir, ts)) = cfg.as_ref() else { return };
    // DXVIEW_SHOT_REAL=1: real seconds (menus pause game time).
    let t = if env_on!("DXVIEW_SHOT_REAL") { real.elapsed_secs() } else { time.elapsed_secs() };
    if let Some(&want) = ts.get(*done) {
        if t >= want {
            let path = format!("{dir}/t{:05.1}.png", want);
            commands.spawn(Screenshot::primary_window()).observe(save_to_disk(path));
            *done += 1;
        }
    } else if t > ts.last().copied().unwrap_or(0.0) + 1.0 {
        exit.write(AppExit::Success);
    }
}
