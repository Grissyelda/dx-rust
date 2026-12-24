//! Parity step 4: the same trace the original writes through the DXTrace mod (tools/parity/trace), from our build.
//!
//! DXVIEW_TRACE=<scenario> plays a scenario from tools/parity/trace/scenarios.txt (held keys, a view direction,
//! teleports) and writes DXTRACE lines to DXVIEW_TRACE_OUT (default <data dir>/trace/ours_<scenario>.log) in the
//! mod's format, ten samples a second of game time:
//!   <t> B <scenario> <map>
//!   <t> P <x> <y> <z> <vx> <vy> <vz> <physics> <health> <head> <torso> <armL> <armR> <legL> <legR> <eye>
//!   <t> N <name> <x> <y> <z> <vx> <vy> <vz> <physics> <state> <anim> <health>
//!   <t> M <name> <x> <y> <z>
//!   <t> F <flag> <0|1>
//!   <t> E
//! Physics numbers are Unreal's EPhysics (1 walking, 2 falling, 3 swimming, 4 flying). The scenario starts 1 s of
//! game time after the map has settled, as the mod's does after the map loads; tools/parity/tracediff.py compares.

use bevy::prelude::*;
use glam::DVec3;
use imsim_core::movement::Physics;
use std::io::Write as _;

const SCENARIOS: &str = include_str!("../../../../tools/parity/trace/scenarios.txt");
const BEGIN_DELAY: f64 = 1.0;

#[derive(Clone, Debug)]
struct Step {
    t: f64,
    cmd: String,
    a: [f64; 3],
}

#[derive(Default)]
struct Input {
    fwd: f64,
    strafe: f64,
    walk: bool,
    duck: bool,
    jump: bool,
    view: Option<(f64, f64)>,
}

#[derive(Resource, Default)]
pub struct TraceState {
    name: String,
    steps: Vec<Step>,
    next: usize,
    settled_at: Option<f64>,
    start: Option<f64>,
    next_sample: f64,
    next_flags: f64,
    input: Input,
    out: Option<std::io::BufWriter<std::fs::File>>,
    movers: Vec<DVec3>,
    flags: std::collections::HashMap<String, bool>,
    ended: bool,
}

/// The scenario named by DXVIEW_TRACE: (map, steps).
fn scenario(name: &str) -> Option<(String, Vec<Step>)> {
    let mut found: Option<(String, Vec<Step>)> = None;
    for line in SCENARIOS.lines() {
        let line = line.split('#').next().unwrap_or("").trim();
        let p: Vec<&str> = line.split_whitespace().collect();
        match p.first() {
            Some(&"scenario") if p.len() >= 3 => {
                if found.is_some() {
                    break;
                }
                if p[1] == name {
                    found = Some((p[2].to_string(), Vec::new()));
                }
            }
            Some(&"at") if p.len() >= 3 => {
                if let Some((_, steps)) = found.as_mut() {
                    let mut a = [0.0; 3];
                    for (i, v) in p[3..].iter().take(3).enumerate() {
                        a[i] = v.parse().unwrap_or(0.0);
                    }
                    steps.push(Step { t: p[1].parse().unwrap_or(0.0), cmd: p[2].to_string(), a });
                }
            }
            _ => {}
        }
    }
    if let Some((_, steps)) = found.as_mut() {
        steps.sort_by(|a, b| a.t.total_cmp(&b.t));
    }
    found
}

/// The map a traced run starts on (DXVIEW_TRACE given), for the start-up map choice.
pub fn start_map() -> Option<String> {
    let name = std::env::var("DXVIEW_TRACE").ok()?;
    scenario(&name).map(|(m, _)| m)
}

fn physics_num(p: Physics) -> u8 {
    match p {
        Physics::Walking => 1,
        Physics::Falling => 2,
        Physics::Swimming => 3,
        Physics::Climbing | Physics::Noclip => 4,
    }
}

impl TraceState {
    fn line(&mut self, t: f64, s: &str) {
        if let Some(o) = self.out.as_mut() {
            let _ = writeln!(o, "{:.3} {}", t, s);
        }
    }
}

fn v3(v: DVec3) -> String {
    format!("{:.2} {:.2} {:.2}", v.x, v.y, v.z)
}

/// Runs before the player's movement (PreUpdate, after the key remap): plays the scenario's held keys into the
/// key state and sets the view, as the mod's TracePlayer.PlayerInput does.
#[allow(clippy::too_many_arguments)]
pub fn trace_input_system(
    mut st: ResMut<TraceState>,
    time: Res<Time<Virtual>>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut cams: Query<&mut crate::FlyCam>,
    mut player: Option<ResMut<crate::Player>>,
    level: Option<Res<crate::LevelRes>>,
) {
    if st.name.is_empty() {
        let Ok(name) = std::env::var("DXVIEW_TRACE") else { return };
        let Some((_, steps)) = scenario(&name) else {
            eprintln!("TRACE: no scenario {name} in tools/parity/trace/scenarios.txt");
            st.name = "-".into();
            st.ended = true;
            return;
        };
        st.name = name;
        st.steps = steps;
    }
    if st.ended || crate::loader::busy() || crate::loader::settling() {
        return;
    }
    let now = time.elapsed_secs_f64();
    let settled = *st.settled_at.get_or_insert(now);
    if st.start.is_none() {
        if now - settled < BEGIN_DELAY {
            return;
        }
        st.start = Some(now);
    }
    let t = now - st.start.unwrap_or(now);
    while st.next < st.steps.len() && st.steps[st.next].t <= t {
        let s = st.steps[st.next].clone();
        st.next += 1;
        match s.cmd.as_str() {
            "fwd" => st.input.fwd = s.a[0],
            "strafe" => st.input.strafe = s.a[0],
            "walk" => st.input.walk = s.a[0] != 0.0,
            "duck" => st.input.duck = s.a[0] != 0.0,
            "jump" => st.input.jump = true,
            "view" => st.input.view = Some((s.a[0], s.a[1])),
            "tp" => {
                // Like the original's SetLocation: a spot inside the level's geometry is refused and the player
                // stays where they are (traced on UNATCO HQ: the original kept the player at the start; placing
                // them in the wall dropped ours out of the world).
                if let Some(p) = player.as_mut() {
                    let to = DVec3::new(s.a[0], s.a[1], s.a[2]);
                    let ext = DVec3::new(p.params.radius, p.params.radius, p.params.height);
                    if level.as_ref().is_some_and(|l| l.0.collision.encroaches(to, ext)) {
                        eprintln!("TRACE: tp to {to:?} refused: inside the level");
                    } else {
                        p.body.location = to;
                        p.body.velocity = DVec3::ZERO;
                    }
                }
            }
            "end" => st.ended = true,
            _ => eprintln!("TRACE: unknown step {}", s.cmd),
        }
    }
    let i = &st.input;
    let mut set = |k: KeyCode, on: bool| {
        if on {
            keys.press(k);
        } else {
            keys.release(k);
        }
    };
    set(KeyCode::KeyW, i.fwd > 0.0);
    set(KeyCode::KeyS, i.fwd < 0.0);
    set(KeyCode::KeyD, i.strafe > 0.0);
    set(KeyCode::KeyA, i.strafe < 0.0);
    set(KeyCode::KeyC, i.duck);
    // DeusExPlayer: with Always Run the walk key walks; without it, holding it runs.
    set(KeyCode::ShiftLeft, i.walk == crate::settings::always_run());
    if i.jump {
        keys.release(KeyCode::Space);
        keys.press(KeyCode::Space);
    } else {
        keys.release(KeyCode::Space);
    }
    st.input.jump = false;
    if let Some((yaw, pitch)) = st.input.view {
        let yaw = yaw / 65536.0 * std::f64::consts::TAU;
        let pitch = if pitch > 32768.0 { pitch - 65536.0 } else { pitch } / 65536.0 * std::f64::consts::TAU;
        for mut c in &mut cams {
            c.yaw = (-yaw - std::f64::consts::FRAC_PI_2) as f32;
            c.pitch = pitch as f32;
        }
    }
}

/// Runs after everything has moved (Last): writes the samples.
#[allow(clippy::too_many_arguments)]
pub fn trace_sample_system(
    mut st: ResMut<TraceState>,
    time: Res<Time<Virtual>>,
    level: Option<Res<crate::LevelRes>>,
    player: Option<Res<crate::Player>>,
    health: Option<Res<crate::ai::PlayerHealth>>,
    flags: Option<Res<crate::ai::GameFlags>>,
    movers: Option<Res<crate::movers::Movers>>,
    npcs: Query<&crate::ai::Npc>,
    mut exit: MessageWriter<AppExit>,
) {
    let Some(start) = st.start else { return };
    let (Some(level), Some(player)) = (level, player) else { return };
    let t = time.elapsed_secs_f64() - start;
    if st.out.is_none() {
        let path = std::env::var("DXVIEW_TRACE_OUT").map(std::path::PathBuf::from).unwrap_or_else(|_| {
            let d = unreal_pkg::paths::data_dir().join("trace");
            d.join(format!("ours_{}.log", st.name))
        });
        if let Some(d) = path.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        match std::fs::File::create(&path) {
            Ok(f) => {
                println!("TRACE: writing {}", path.display());
                st.out = Some(std::io::BufWriter::new(f));
            }
            Err(e) => {
                eprintln!("TRACE: can't write {}: {e}", path.display());
                st.start = None;
                st.ended = true;
                return;
            }
        }
        let map = level.0.name.trim_end_matches(".dx").trim_end_matches(".DX");
        let head = format!("B {} {}", st.name, map);
        st.line(0.0, &head);
        st.movers = movers.as_ref().map(|m| m.rt.iter().map(|r| r.location).collect()).unwrap_or_default();
        if let Some(f) = flags.as_ref() {
            let snap: Vec<(String, bool)> = f.0.iter().filter_map(|(n, v, _)| bool_of(v).map(|b| (n.to_string(), b))).collect();
            st.flags.extend(snap);
        }
    }
    let done = st.ended;
    if t + 1e-4 >= st.next_sample || done {
        st.next_sample += 0.1;
        let b = &player.body;
        let mut s = format!("P {} {} {}", v3(b.location), v3(b.velocity), physics_num(b.physics));
        match health.as_ref() {
            Some(h) => {
                s += &format!(" {:.0}", h.hp);
                for p in h.parts {
                    s += &format!(" {:.0}", p);
                }
            }
            None => s += " - - - - - - -",
        }
        s += &format!(" {:.2}", player.eye_height);
        st.line(t, &s);
        let mut rows: Vec<(String, String)> = Vec::new();
        for n in &npcs {
            let Some(a) = level.0.actors.get(n.actor) else { continue };
            let (loc, vel, phys) = match &n.body {
                Some(c) => (c.location, c.velocity, physics_num(c.physics)),
                None => continue,
            };
            rows.push((a.name.clone(), format!("N {} {} {} {} {:?} - -", a.name, v3(loc), v3(vel), phys, n.state)));
        }
        rows.sort();
        for (_, r) in rows {
            st.line(t, &r);
        }
        if let Some(m) = movers.as_ref() {
            for (i, rt) in m.rt.iter().enumerate() {
                if i >= st.movers.len() || (rt.location - st.movers[i]).length() <= 0.5 {
                    continue;
                }
                st.movers[i] = rt.location;
                let name = level.0.movers.get(i).map(|x| x.name.clone()).unwrap_or_else(|| format!("Mover{i}"));
                let l = format!("M {} {}", name, v3(rt.location));
                st.line(t, &l);
            }
        }
    }
    if t + 1e-4 >= st.next_flags || done {
        st.next_flags += 0.5;
        if let Some(f) = flags.as_ref() {
            let snap: Vec<(String, bool)> = f.0.iter().filter_map(|(n, v, _)| bool_of(v).map(|b| (n.to_string(), b))).collect();
            for (n, b) in snap {
                if st.flags.get(&n) != Some(&b) {
                    st.flags.insert(n.clone(), b);
                    st.line(t, &format!("F {} {}", n, b as u8));
                }
            }
        }
    }
    if done {
        st.line(t, "E");
        if let Some(o) = st.out.as_mut() {
            let _ = o.flush();
        }
        st.out = None;
        st.start = None;
        println!("TRACE: {} done", st.name);
        exit.write(AppExit::Success);
    }
}

fn bool_of(v: &imsim_core::flags::FlagValue) -> Option<bool> {
    match v {
        imsim_core::flags::FlagValue::Bool(b) => Some(*b),
        _ => None,
    }
}
