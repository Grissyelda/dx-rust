//! Scripted shooting for test runs.

use super::*;

/// Developer aid: `DXVIEW_FIRETEST="ue_x;ue_y;ue_z;ue_yaw_deg;pitch_deg;shots;out.png"` stands the player there, raises
/// the belt-slot-1 weapon and fires the given number of shots, then saves a screenshot and exits.
#[derive(Resource)]
pub struct FireTest {
    pub pos: DVec3,
    pub yaw: f32,
    pub pitch: f32,
    pub shots: u32,
    pub out: String,
    pub t: f32,
    pub fired: u32,
    pub next: f32,
    pub done_frames: u32,
    /// Belt slot to raise (default 1, the pistol).
    pub slot: usize,
    pub aim_shot: bool,
    /// Keep the view on this placed actor (by name), e.g. a patrolling trooper.
    pub track: Option<String>,
    /// After the tracked pawn goes down, look at the body and search it.
    pub search: bool,
    pub searched_at: Option<f32>,
}

/// A test step took the camera over (loader GOTO "gore"): the fire test lets go of it and doesn't end the run.
pub static FIRETEST_RELEASED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn fire_test_cfg() -> Option<FireTest> {
    let v = env_val!("DXVIEW_FIRETEST").map(str::to_owned)?;
    let p: Vec<&str> = v.split(';').collect();
    let f = |i: usize| p.get(i).and_then(|s| s.parse::<f64>().ok()).unwrap_or(0.0);
    Some(FireTest {
        pos: DVec3::new(f(0), f(1), f(2)),
        yaw: f(3) as f32,
        pitch: f(4) as f32,
        shots: f(5) as u32,
        out: p.get(6).unwrap_or(&"firetest.png").to_string(),
        t: 0.0,
        fired: 0,
        next: env_val!("DXVIEW_FIRETEST_DELAY").map(str::to_owned).and_then(|v| v.parse().ok()).unwrap_or(1.2),
        done_frames: 0,
        slot: p.get(7).and_then(|s| s.parse().ok()).unwrap_or(1),
        aim_shot: false,
        track: p.get(8).filter(|s| !s.is_empty()).map(|s| s.to_string()),
        search: p.get(9).map(|s| *s == "search").unwrap_or(false),
        searched_at: None,
    })
}

#[allow(clippy::too_many_arguments)]
pub fn fire_test(
    mut commands: Commands,
    time: Res<Time>,
    ft: Option<ResMut<FireTest>>,
    mut player: ResMut<Player>,
    mut cam: Single<&mut FlyCam, Without<SkyCam>>,
    mut scripted: ResMut<ScriptedInput>,
    weapons: Res<Weapons>,
    level: Res<LevelRes>,
    blockers: Res<Blockers>,
    mut exit: MessageWriter<AppExit>,
    mut frob: ResMut<crate::pickups::FrobRequest>,
    bodies: Query<&crate::ai::Npc>,
) {
    let Some(mut ft) = ft else { return };
    if FIRETEST_RELEASED.load(std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    let dt = time.delta_secs().min(0.05);
    if ft.t == 0.0 {
        player.noclip = false;
        let params = player.params.clone();
        player.body = imsim_core::movement::Character::new(ft.pos);
        player.body.settle(
            &World {
                level: &level.0,
                blockers: &blockers.list,
                ignore: None,
                pushable: None,
                movers: None,
            },
            &params,
        );
    }
    cam.yaw = (-ft.yaw - 90.0).to_radians();
    cam.pitch = ft.pitch.to_radians();
    if let Some(name) = &ft.track {
        if ft.t < 0.05 {
            println!(
                "FIRETEST tracking {name}: found={}",
                blockers
                    .list
                    .iter()
                    .any(|c| level.0.actors[c.actor].name.eq_ignore_ascii_case(name))
            );
        }
        // A downed pawn: look at the body on the floor and search it once.
        let down = bodies.iter().find(|n| {
            level.0.actors[n.actor].name.eq_ignore_ascii_case(name)
                && n.state == crate::ai::NpcState::Dead
        });
        if let (true, Some(n)) = (ft.search, down) {
            let c = blockers.list[n.blocker].center - DVec3::new(0.0, 0.0, n.params.height - 10.0);
            let eye = player.body.location + DVec3::new(0.0, 0.0, player.params.height * 0.8);
            let to = c - eye;
            cam.yaw = (-(to.y.atan2(to.x).to_degrees() as f32) - 90.0).to_radians();
            cam.pitch = to.z.atan2(DVec3::new(to.x, to.y, 0.0).length()) as f32;
            if ft.searched_at.is_none() {
                ft.searched_at = Some(ft.t);
            } else if ft
                .searched_at
                .map(|t| ft.t - t > 1.5 && ft.t - t < 1.6)
                .unwrap_or(false)
            {
                frob.0 = true;
            }
        } else if let Some(c) = blockers
            .list
            .iter()
            .find(|c| c.radius > 0.0 && level.0.actors[c.actor].name.eq_ignore_ascii_case(name))
        {
            let eye = player.body.location + DVec3::new(0.0, 0.0, player.params.height * 0.8);
            let to = c.center + DVec3::new(0.0, 0.0, c.height * 0.3) - eye;
            let yaw = to.y.atan2(to.x).to_degrees() as f32;
            let pitch =
                to.z.atan2(DVec3::new(to.x, to.y, 0.0).length())
                    .to_degrees() as f32;
            cam.yaw = (-yaw - 90.0).to_radians();
            cam.pitch = pitch.to_radians();
        }
    }
    ft.t += dt;
    if ft.t > 0.3 && weapons.held.is_none() && ft.fired == 0 {
        scripted.select = Some(ft.slot);
    }
    // A screenshot just before the first shot shows the crosshair on the target.
    if !ft.aim_shot
        && ft.t >= ft.next - 0.05
        && weapons
            .held
            .as_ref()
            .map(|h| h.state == WState::Idle)
            .unwrap_or(false)
    {
        ft.aim_shot = true;
        let aim_out = ft.out.replace(".png", "_aim.png");
        commands
            .spawn(bevy::render::view::screenshot::Screenshot::primary_window())
            .observe(bevy::render::view::screenshot::save_to_disk(aim_out));
    }
    if ft.fired < ft.shots && ft.t >= ft.next {
        if weapons
            .held
            .as_ref()
            .map(|h| h.state == WState::Idle)
            .unwrap_or(false)
        {
            scripted.fire = true;
            ft.fired += 1;
            println!("FIRETEST shot {}", ft.fired);
        }
        ft.next = ft.t + 0.3;
    }
    let search_pending =
        ft.search && ft.searched_at.map(|t| ft.t - t < 3.0).unwrap_or(true) && ft.t < ft.next + 6.0;
    if ft.fired >= ft.shots && ft.t >= ft.next + 1.5 && !search_pending {
        ft.done_frames += 1;
        if ft.done_frames == 1 {
            commands
                .spawn(bevy::render::view::screenshot::Screenshot::primary_window())
                .observe(bevy::render::view::screenshot::save_to_disk(ft.out.clone()));
        }
        if ft.done_frames == 30 {
            exit.write(AppExit::Success);
        }
    }
}
