//! The whole body simulated on a floor, without a game: does it stagger, fall and come to rest without flying apart?

use super::*;
use reflex::{Body, Phase, Reflex};
use std::time::Duration;

#[derive(Component)]
struct Doll {
    bodies: Vec<Entity>,
    muscles: Vec<Muscle>,
    reflex: Option<Reflex>,
    life: f32,
}

const G: f32 = 18.1;

/// Standing with the arms hanging (0) or folded across the chest (1), or hands on the head (2).
fn pose(kind: u32) -> [(Vec3, Vec3); 11] {
    let v = Vec3::new;
    let arm = |s: f32| match kind {
        1 => [(v(s * 0.2, 1.42, 0.0), v(s * 0.24, 1.14, -0.06)), (v(s * 0.24, 1.14, -0.06), v(s * -0.14, 1.2, -0.2 - 0.02 * s))],
        2 => [(v(s * 0.2, 1.42, 0.0), v(s * 0.38, 1.6, -0.08)), (v(s * 0.38, 1.6, -0.08), v(s * 0.08, 1.78, -0.1))],
        _ => [(v(s * 0.2, 1.42, 0.0), v(s * 0.26, 1.14, 0.03)), (v(s * 0.26, 1.14, 0.03), v(s * 0.24, 0.78, -0.1))],
    };
    let leg = |s: f32| [(v(s * 0.1, 0.92, 0.0), v(s * 0.11, 0.5, -0.03)), (v(s * 0.11, 0.5, -0.03), v(s * 0.12, 0.03, 0.03))];
    let ([al, fl], [ar, fr], [tl, sl], [tr, sr]) = (arm(-1.0), arm(1.0), leg(-1.0), leg(1.0));
    [(v(0.0, 0.95, 0.0), v(0.0, 1.17, 0.0)), (v(0.0, 1.17, 0.0), v(0.0, 1.5, 0.0)), (v(0.0, 1.5, 0.0), v(0.0, 1.76, -0.02)), al, fl, ar, fr, tl, sl, tr, sr]
}

fn act(time: Res<Time>, mut q: Query<&mut Doll>, mut b: Query<(&Position, &Rotation, &mut LinearVelocity, &mut AngularVelocity)>) {
    let dt = time.delta_secs();
    for mut d in &mut q {
        let d = &mut *d;
        d.life += dt;
        let mut st = [Body::default(); 11];
        for (i, e) in d.bodies.iter().enumerate() {
            let (p, r, v, w) = b.get(*e).unwrap();
            st[i] = Body { p: p.0, r: r.0, v: v.0, w: w.0 };
        }
        if let Some(x) = d.reflex.as_mut() {
            x.step(&mut st, G, dt, |_| Some(0.0));
        }
        muscles(&mut st, &d.muscles, d.reflex.as_ref(), d.life, 0.0, 0.0, false, dt);
        for (i, e) in d.bodies.iter().enumerate() {
            let (_, _, mut v, mut w) = b.get_mut(*e).unwrap();
            v.0 = st[i].v;
            w.0 = st[i].w;
        }
    }
}

pub struct Run {
    /// Fastest any part ever moved (m/s) after the first tenth of a second, the longest it stood, steps taken, the
    /// fastest at the end, and the hips' height then.
    pub fastest: f32,
    pub stood: f32,
    pub last: f32,
    pub hips: f32,
    pub gap: f32,
    /// The most a knee's or elbow's hinge was wrung (degrees), and which.
    pub twist: (f32, usize),
}

fn run(part: usize, dir: Vec3, damage: f32, seed: f32, reflexes: bool, kind: u32, log: bool) -> Run {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, bevy::transform::TransformPlugin, bevy::asset::AssetPlugin::default(), bevy::mesh::MeshPlugin, PhysicsPlugins::default()))
        .insert_resource(Gravity(Vec3::NEG_Y * G))
        .insert_resource(SubstepCount(10))
        .insert_resource(avian3d::dynamics::solver::SolverConfig { max_overlap_solve_speed: 0.6, ..default() })
        .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(1.0 / 64.0)))
        .add_systems(FixedUpdate, act);
    app.finish();
    app.world_mut().spawn((RigidBody::Static, Collider::cuboid(40.0, 1.0, 40.0), Friction::new(0.9), CollisionLayers::new(1u32, 2u32), Transform::from_xyz(0.0, -0.5, 0.0)));
    let segs = pose(kind);
    let kick = (damage * 0.12).clamp(1.5, 7.0);
    let vels = hit_velocities(part, dir, kick, Vec3::ZERO);
    let built = build(&mut app.world_mut().commands(), &segs, Vec3::X, &vels, CollisionLayers::new(2u32, 3u32));
    let mut st = [Body::default(); 11];
    for i in 0..11 {
        st[i].p = built.frames[i].w_axis.truncate();
        st[i].r = Quat::from_mat4(&built.frames[i]);
    }
    let lens = std::array::from_fn(|i| segs[i].0.distance(segs[i].1));
    let inertia = std::array::from_fn(|i| part_inertia(PARTS[i].mass, PARTS[i].radius * 1.2, lens[i]).0);
    let hit = (segs[part].0 + segs[part].1) * 0.5 - dir * 0.1;
    let ankle = |i: usize| segs[i].0 + (segs[i].1 - segs[i].0) / 1.15;
    let reflex = reflexes.then(|| Reflex::new(&st, lens, inertia, Vec3::NEG_Z, Vec3::X, [ankle(8), ankle(10)], part, hit, damage, seed));
    let hinges: Vec<Muscle> = built.muscles.iter().filter(|m| PARTS[m.child].hinge.is_some()).copied().collect();
    let mut reflex = reflex;
    if let Some(x) = reflex.as_mut() {
        for m in &built.muscles {
            x.hinges[m.child] = m.hinge;
        }
    }
    let (bodies, anchors) = (built.bodies.clone(), built.anchors.clone());
    app.world_mut().spawn(Doll { bodies: built.bodies, muscles: built.muscles, reflex, life: 0.0 });
    app.world_mut().flush();
    let mut out = Run { fastest: 0.0, stood: 0.0, last: 0.0, hips: 0.0, gap: 0.0, twist: (0.0, 0) };
    for f in 0..64 * 7 {
        app.update();
        let t = f as f32 / 64.0;
        let world = app.world_mut();
        let ph = world.query::<&Doll>().single(world).unwrap().reflex.as_ref().map(|r| r.phase);
        let get = |e: Entity| (world.get::<Position>(e).unwrap().0, world.get::<Rotation>(e).unwrap().0, world.get::<LinearVelocity>(e).unwrap().0);
        let (mut most, mut who) = (0.0f32, 0);
        for (i, e) in bodies.iter().enumerate() {
            let v = get(*e).2.length();
            assert!(v.is_finite());
            if v > most {
                (most, who) = (v, i);
            }
        }
        let gap = anchors.iter().map(|(a, b, la, lb)| { let (pa, qa, _) = get(bodies[*a]); let (pb, qb, _) = get(bodies[*b]); (pa + qa * *la).distance(pb + qb * *lb) }).fold(0.0f32, f32::max);
        for m in &hinges {
            // How far the hinge's axis on one bone is off the other's.
            let tw = (get(bodies[m.child]).1 * m.hinge.0).angle_between(get(bodies[m.parent]).1 * m.hinge.1).to_degrees();
            if tw.abs() > out.twist.0 {
                out.twist = (tw.abs(), m.child);
            }
        }
        if log && t < 0.6 {
            let l: Vec<String> = hinges.iter().map(|m| {
                let (qc, qp) = (get(bodies[m.child]).1, get(bodies[m.parent]).1);
                format!("{}: wrung {:.0} bend {:.0}", m.child, (qc * m.hinge.0).angle_between(qp * m.hinge.1).to_degrees(), (qc * Vec3::Y).angle_between(qp * Vec3::Y).to_degrees())
            }).collect();
            println!("   {t:.3} {}", l.join("  "));
        }
        let hips = get(bodies[0]).0;
        if log && f % 8 == 0 {
            println!("t {t:.2} {ph:?} fastest {most:.2} ({who}) hips {hips:.2?} chest up {:.2} gap {gap:.3}", (get(bodies[1]).1 * Vec3::Y).y);
        }
        if t > 0.1 {
            out.fastest = out.fastest.max(most);
            out.gap = out.gap.max(gap);
        }
        if ph == Some(Phase::Stand) {
            out.stood = t;
        }
        (out.last, out.hips) = (most, hips.y);
    }
    out
}

/// SIM="part,dx,dz,damage,seed" prints one run.
#[test]
fn one() {
    let Ok(v) = std::env::var("SIM") else { return };
    let v: Vec<f32> = v.split(',').map(|x| x.parse().unwrap()).collect();
    run(v[0] as usize, Vec3::new(v[1], 0.0, v[2]).normalize(), v[3], v[4], v[5] > 0.0, v[6] as u32, true);
}

#[test]
fn bodies_fall_calmly() {
    let mut bad = Vec::new();
    let (mut wrung, mut all) = (0, 0);
    for (part, damage) in [(1, 20.0), (1, 45.0), (0, 20.0), (3, 25.0), (6, 25.0), (8, 25.0), (9, 25.0)] {
        for (k, dir) in [Vec3::Z, Vec3::NEG_Z, Vec3::X, Vec3::new(-0.7, 0.0, 0.7)].into_iter().enumerate() {
            for (kind, reflexes) in [(0, false), (0, true), (1, true), (2, true)] {
                let r = run(part, dir, damage, 0.15 + 0.23 * k as f32, reflexes, kind, false);
                let line = format!("pose {kind} part {part} dmg {damage} dir {k} reflex {reflexes}: fastest {:.1} stood {:.2} gap {:.3} end {:.2} hips {:.2} twist {:.0} ({})", r.fastest, r.stood, r.gap, r.last, r.hips, r.twist.0, r.twist.1);
                println!("{line}");
                all += 1;
                wrung += u32::from(r.twist.0 > 40.0);
                if r.fastest > 13.0 || r.last > 0.6 || r.hips > 0.5 || r.gap > 0.3 {
                    bad.push(line);
                }
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
    // (A raised arm can still catch on the head and turn; knees and elbows otherwise only bend.)
    assert!(wrung * 20 < all, "{wrung} of {all} had a knee or elbow wrung");
}
