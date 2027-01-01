//! The player on foot, in water, on ladders and in the air: looking, walking, crouching, leaning, jumping.

use crate::*;

/// Player tuning from the game's own class defaults (JCDentonMale), falling back to known values.
pub fn player_params(root: &std::path::Path) -> (MoveParams, f64, f64) {
    use unreal_pkg::props::{find, Value};
    let mut db = unreal_pkg::classes::ClassDb::open(&root.join("System"));
    let d = db.defaults(tnmmode::player_class());
    let z = db.defaults("ZoneInfo");
    let f = |list: &[unreal_pkg::props::Property], n: &str, dflt: f64| match find(list, n) {
        Some(Value::Float(v)) => *v as f64,
        _ => dflt,
    };
    let mut p = MoveParams::default();
    p.radius = f(&d, "CollisionRadius", p.radius);
    p.height = f(&d, "CollisionHeight", p.height);
    p.ground_speed = f(&d, "GroundSpeed", p.ground_speed);
    p.accel_rate = f(&d, "AccelRate", p.accel_rate);
    p.jump_z = f(&d, "JumpZ", p.jump_z);
    p.air_control = f(&d, "AirControl", p.air_control);
    p.max_step_height = f(&d, "MaxStepHeight", p.max_step_height);
    p.mass = f(&d, "Mass", p.mass);
    p.ground_friction = f(&z, "ZoneGroundFriction", p.ground_friction);
    p.terminal_velocity = f(&z, "ZoneTerminalVelocity", p.terminal_velocity);
    if let Some(Value::Vector(g)) = find(&z, "ZoneGravity") {
        p.gravity = DVec3::new(g[0] as f64, g[1] as f64, g[2] as f64);
    }
    // Lay D Denton's eye is 2 units lower (JCDentonMale.TravelPostAccept).
    let eye = f(&d, "BaseEyeHeight", 40.0) - if travel::female() { 2.0 } else { 0.0 };
    (p, eye, f(&d, "Bob", 0.016))
}

/// The player resource for a freshly loaded map: standing at its PlayerStart, settled onto the floor.
pub fn make_player(level: &Level, (params, eye_height, bob): (MoveParams, f64, f64)) -> Player {
    let start = level
        .player_start
        .as_ref()
        .map(|p| bevy_to_ue(p.position))
        .unwrap_or([0.0; 3]);
    let mut body = Character::new(DVec3::new(
        start[0] as f64,
        start[1] as f64,
        start[2] as f64,
    ));
    body.settle(
        &World {
            level,
            blockers: &level.blockers,
            ignore: None,
            pushable: None,
            movers: None,
        },
        &params,
    );
    println!("player: {:?} at {:?}", body.physics, body.location);
    Player {
        body,
        stand_height: params.height,
        stand_eye: eye_height,
        crouched: false,
        force_duck: false,
        crouch_on: false,
        was_crouch_on: false,
        duck_btn: false,
        last_duck: false,
        lean: 0.0,
        peek: 0.0,
        params,
        eye_height,
        view: ViewBob::new(bob, eye_height),
        noclip: shot_cfg().is_some(),
        unlock_all: false,
        swimming: false,
        swim_out: None,
    }
}

/// What fly's steps read each frame: the input and the world as it stands (none of it is written).
pub(crate) struct FlyCx<'a> {
    pub(crate) time: &'a Time,
    pub(crate) keys: &'a ButtonInput<KeyCode>,
    pub(crate) mouse: &'a ButtonInput<MouseButton>,
    pub(crate) level: &'a Level,
    pub(crate) blockers: &'a Blockers,
    pub(crate) movers: &'a movers::Movers,
    pub(crate) carrying: &'a carry::Carrying,
    pub(crate) weapons: &'a weapons::Weapons,
}

impl<'a> FlyCx<'a> {
    /// The player's collision world: the level BSP, the live cylinders (with the pushable masses) and the movers.
    pub(crate) fn world(&self) -> World<'a> {
        World {
            level: self.level,
            blockers: &self.blockers.list,
            ignore: None,
            pushable: Some(&self.blockers.pushable_mass),
            movers: Some(&self.movers.rt),
        }
    }
}

/// The scripted walk test's input this frame (walk_test_step).
#[derive(Clone, Copy)]
pub(crate) struct TestIn {
    pub(crate) forward: bool,
    pub(crate) dt: Option<f64>,
    pub(crate) frob: bool,
    pub(crate) crouch: bool,
}

static WALKING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// At the walking pace (bIsWalking).
pub fn walking() -> bool {
    WALKING.load(std::sync::atomic::Ordering::Relaxed)
}

/// The walking branch's view axes and wanted move, built up step by step (walk_move).
pub(crate) struct Walk {
    /// The view's forward / right in Bevy space (the free third-person camera's when it's on).
    pub(crate) f: Vec3,
    pub(crate) r: Vec3,
    /// The same on the Unreal ground plane.
    pub(crate) fu: DVec3,
    pub(crate) ru: DVec3,
    pub(crate) wish: DVec3,
    /// The pad's stick decided walk (Some(true)) or run (Some(false)).
    pub(crate) stick_walk: Option<bool>,
    /// AugDrone is flying: the keys move the drone, not the player.
    pub(crate) drone: bool,
}

/// Player input and movement: look, then walking / swimming / climbing (or Debug Mode's fly mode), the eye.
pub(crate) fn fly(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    motion: Res<AccumulatedMouseMotion>,
    scroll: Res<AccumulatedMouseScroll>,
    cursor: Single<&CursorOptions>,
    mut q: Single<(&mut Transform, &mut FlyCam), Without<SkyCam>>,
    mut sky: Single<&mut Transform, With<SkyCam>>,
    mut player: ResMut<Player>,
    level: Res<LevelRes>,
    blockers: Res<Blockers>,
    mut decos: Query<&mut Deco>,
    mut walk_test: Option<ResMut<WalkTest>>,
    movers_res: Res<movers::Movers>,
    mut frob_req: ResMut<pickups::FrobRequest>,
    (carrying, mut ph, weapons_res, mut scripted, mouse): (
        Res<carry::Carrying>,
        ResMut<ai::PlayerHealth>,
        Res<weapons::Weapons>,
        ResMut<weapons::ScriptedInput>,
        Res<ButtonInput<MouseButton>>,
    ),
) {
    let _prof = crate::prof::scope("main::fly");
    if ph.dead || cinematic::active() {
        return; // death.rs / cinematic.rs own the camera
    }
    let (tf, cam) = &mut *q;
    let cx = FlyCx {
        time: &time,
        keys: &keys,
        mouse: &mouse,
        level: &level.0,
        blockers: &blockers,
        movers: &movers_res,
        carrying: &carrying,
        weapons: &weapons_res,
    };
    // Scripted walk test: fixed timestep, W held.
    let test = walk_test_step(&cx, &mut walk_test, &mut player, cam, &mut scripted);
    let free_cam = look_step(&cx, &motion, &scroll, &cursor, cam, &player);
    // Leaning rolls the view: ViewRotation.Roll = curLeanDist * 20 (Unreal units).
    // ViewShake adds its own roll and eye bob (PlayerPawn.ViewShake).
    let (shake_roll, shake_vert) = crate::shake::tick(time.delta_secs());
    // The Nameless Mod's AustralianOutback cheat: the view upside down (ViewRotation.Roll + 32768).
    let upside = if crate::tnmcheats::australian() { 32768.0 } else { 0.0 };
    let roll = (((player.lean + player.peek) * 20.0 + shake_roll + upside) / 65536.0 * std::f64::consts::TAU) as f32;
    tf.rotation = Quat::from_rotation_y(cam.yaw)
        * Quat::from_rotation_x(cam.pitch)
        * Quat::from_rotation_z(-roll);
    if test.frob {
        frob_req.0 = true;
    }
    toggle_noclip(&cx, &mut player, tf);
    if !player.noclip {
        walk_move(&cx, test, &mut player, tf, cam, &mut ph, &mut decos, free_cam, roll, shake_vert);
        sky.rotation = tf.rotation;
        return;
    }
    noclip_fly(&cx, tf, cam);
    sky.rotation = tf.rotation;
}

/// The scripted walk test (DXVIEW_WALKTEST): its first frame puts the body at the start, then fixed 60 Hz steps
/// with W held, then the frob it asks for.
pub(crate) fn walk_test_step(
    cx: &FlyCx,
    walk_test: &mut Option<ResMut<WalkTest>>,
    player: &mut ResMut<Player>,
    cam: &mut Mut<FlyCam>,
    scripted: &mut ResMut<weapons::ScriptedInput>,
) -> TestIn {
    let mut test_forward = false;
    let mut test_dt = None;
    let mut test_frob = false;
    let test_crouch = walk_test.as_ref().is_some_and(|w| w.crouch);
    if let Some(wt) = walk_test.as_deref_mut() {
        if wt.t == 0.0 {
            player.noclip = false;
            let params = player.params.clone();
            player.body = Character::new(wt.start);
            player.body.settle(&cx.world(), &params);
            cam.yaw = (-wt.yaw_deg - 90.0).to_radians();
            cam.pitch = wt.pitch_deg.to_radians();
            // DXVIEW_WALKTEST_SELECT=<belt slot>: hold that belt item during the test.
            if let Some(slot) = env_val!("DXVIEW_WALKTEST_SELECT").map(str::to_owned).and_then(|v| v.parse().ok()) {
                scripted.select = Some(slot);
            }
        }
        if wt.t < wt.secs {
            test_forward = true;
            test_dt = Some(1.0 / 60.0);
            wt.t += 1.0 / 60.0;
        } else if wt.t < wt.secs + wt.frob_then {
            test_dt = Some(1.0 / 60.0);
            wt.t += 1.0 / 60.0;
            if !wt.frobbed {
                wt.frobbed = true;
                test_frob = true;
            }
        }
    }
    TestIn { forward: test_forward, dt: test_dt, frob: test_frob, crouch: test_crouch }
}

/// Mouse / right-stick look (or the free third-person camera's orbit), the input note for idle fidgets, and the
/// fly-mode speed wheel. Returns whether the free third-person camera is on.
pub(crate) fn look_step(
    cx: &FlyCx,
    motion: &AccumulatedMouseMotion,
    scroll: &AccumulatedMouseScroll,
    cursor: &CursorOptions,
    cam: &mut Mut<FlyCam>,
    player: &Player,
) -> bool {
    let (time, keys, mouse) = (cx.time, cx.keys, cx.mouse);
    // Third person's free camera: the look turns the camera round JC, not JC (thirdperson.rs).
    if let Some((y, p)) = thirdperson::sync(cam.yaw, cam.pitch) {
        cam.yaw = y;
        cam.pitch = p;
    }
    let free_cam = thirdperson::free();
    let mut looked = false;
    // While the Diegetic Healing overlay is up, the mouse / right stick move its medkit cursor instead.
    if cursor.grab_mode == CursorGrabMode::Locked && !healui::active() && (!computers::open() || diegetic::live()) && !diegetic::virtual_cursor() && !crate::radish::active() {
        // MouseSensitivity (default 3) scales the look; Invert Mouse flips the pitch.
        let k = 0.0022 * crate::settings::mouse_sensitivity() / 3.0;
        let inv = if crate::settings::invert_mouse() { -1.0 } else { 1.0 };
        // The gamepad's right stick turns at a rate (gamepad.rs).
        let pad = gamepad::look_delta(time.delta_secs()) + touch::look_delta() + crate::onehand::look_delta(time.delta_secs());
        // (The desktop touch test: the mouse is a finger, so its motion isn't mouse look.)
        let mouse = if touch::emulating() || crate::onehand::wheel_open() || crate::augwheel::open() { Vec2::ZERO } else { motion.delta };
        let dyaw = mouse.x * k + pad.x;
        let dpitch = -inv * mouse.y * k + pad.y;
        looked = dyaw != 0.0 || dpitch != 0.0;
        if free_cam {
            thirdperson::orbit_look(dyaw, dpitch);
        } else {
            cam.yaw -= dyaw;
            cam.pitch = (cam.pitch + dpitch).clamp(-1.55, 1.55);
        }
    }
    thirdperson::note_input(
        looked
            || keys.get_pressed().next().is_some()
            || mouse.get_pressed().next().is_some()
            || gamepad::move_axes().is_some_and(|a| a.length() > 0.1),
        time.delta_secs(),
    );
    if scroll.delta.y != 0.0 && player.noclip && !crate::spawnmenu::open() {
        cam.speed = (cam.speed * (1.0 + 0.15 * scroll.delta.y.signum())).clamp(0.5, 200.0);
    }
    free_cam
}

/// Debug Mode's V: fly mode on / off; leaving it drops the body where the camera is.
pub(crate) fn toggle_noclip(cx: &FlyCx, player: &mut ResMut<Player>, tf: &Transform) {
    // The Nameless Mod's Fly / Ghost / Walk cheats ask for a state.
    let cheat = crate::tnmcheats::take_noclip().filter(|&on| on != player.noclip);
    if cheat.is_some() || (cx.keys.just_pressed(KeyCode::KeyV) && crate::settings::debug_mode()) {
        player.noclip = !player.noclip;
        crate::tnmcheats::note_noclip(player.noclip);
        if !player.noclip {
            // Drop the body where the camera is.
            let ue = bevy_to_ue(tf.translation.to_array());
            let eye = player.eye_height;
            let params = player.params.clone();
            player.body =
                Character::new(DVec3::new(ue[0] as f64, ue[1] as f64, ue[2] as f64 - eye));
            player.body.settle(&cx.world(), &params);
        }
    }
}

/// The walking branch (PlayerWalking / PlayerSwimming / ladders): the wanted move, crouch, lean, the physics
/// steps, jump and landing, then the eye.
pub(crate) fn walk_move(
    cx: &FlyCx,
    test: TestIn,
    player: &mut ResMut<Player>,
    tf: &mut Mut<Transform>,
    cam: &mut Mut<FlyCam>,
    ph: &mut ResMut<ai::PlayerHealth>,
    decos: &mut Query<&mut Deco>,
    free_cam: bool,
    roll: f32,
    shake_vert: f64,
) {
    let mut w = walk_wish(cx, test, tf, free_cam);
    // The Nameless Mod's Radish Adventure: side-on controls (radish.rs).
    let plat_jump = crate::radish::active() && platform_wish(cx, &mut w, tf, cam);
    if free_cam {
        face_free_cam(cx, &w, tf, cam, roll);
    }
    drone_step(cx, &mut w, player);
    swim_wish(cx, test, &mut w, player);
    // Ladders (faces in a "Ladder" texture group): touching one there's no gravity, and pushing into it climbs
    // - up, or down when looking down; walking away or off the side lets go.
    if !player.noclip && player.body.physics != Physics::Swimming {
        ladder_step(cx, &mut w, player, tf, cam.pitch);
    }
    let carried_mass = cx.carrying.held.as_ref().map(|h| h.mass).unwrap_or(0.0);
    // Can't jump with anything heavier than 20 in your arms; carrying slows you by Mass * 2.
    // DoJump: nothing heavier than 20 in your arms. Setting FixCarryJump: with the Muscle aug running, half of
    // what it lets you lift is no hindrance.
    let carry_limit = if setting!("FixCarryJump") > 0.5 && crate::abilities::aug_active("AugMuscle") {
        crate::carry::max_lift() * 0.5
    } else {
        20.0
    };
    let jump = (cx.keys.just_pressed(KeyCode::Space) || plat_jump) && carried_mass <= carry_limit && !player.swimming && !w.drone;
    let world = actors::SwimWorld(cx.world());
    let z_before = player.body.location.z;
    // Crouch (DeusExPlayer.HandleWalking / SetBasedPawnSize): hold C. Ducking shrinks the cylinder to 16 with the
    // feet kept on the floor, the eye drops with it, and you move at walking pace. You stay down while there
    // isn't room to stand (bForceDuck).
    let (leg_speed, legless) = ph.speed_factor();
    let (stand_h, delta_eye) = crouch_step(cx, test, &world, w.drone, legless, player);
    lean_step(cx, test, &world, &w, stand_h, delta_eye, player);
    let mut params = move_params(cx, &w, player, carried_mass, leg_speed);
    // An overhaul's own rules for how he moves (scripts/vitals.rs): his pace and his wind, and his jump.
    let theirs = scripts::vitals::on() && !player.noclip && !w.drone;
    let (floor, fwd) = (if theirs { floor_of(cx, player) } else { "" }, w.fu.normalize_or_zero());
    let stance = |player: &Player, params: &MoveParams, vel: DVec3| scripts::vitals::Stance {
        at: player.body.location,
        vel,
        yaw: fwd.y.atan2(fwd.x),
        size: [params.radius, params.height],
        crouched: player.crouched,
        ladder: player.body.physics == Physics::Climbing,
        falling: player.body.physics == Physics::Falling,
        swimming: player.swimming,
        water: floor == "Water",
        load: if cx.weapons.corpse.is_some() { 40.0 } else { carried_mass },
        corpse: cx.weapons.corpse.is_some(),
        armed: cx.weapons.held.is_some(),
        jump_z: params.jump_z,
        floor,
        world: &world,
    };
    let mut jump = jump;
    if theirs && !player.swimming {
        let step = cx.time.delta_secs_f64().min(0.1);
        let vel = if w.wish.length_squared() > 0.01 { player.body.velocity } else { DVec3::ZERO };
        let st = stance(player, &params, vel);
        if let Some(pace) = scripts::vitals::pace(ph, &st, params.walking, step) {
            params.ground_speed = pace.speed * if ragdoll::dragging() { 0.5 } else { 1.0 } * aimmode::speed_mult();
            params.walking = pace.walking;
        }
        if jump && player.body.physics == Physics::Walking {
            if let Some(up) = scripts::vitals::jump(ph, &st) {
                jump = up.is_some();
                params.jump_z = up.unwrap_or(params.jump_z);
            }
        }
    }
    // Standing on a mover that moved this frame: ride it (movers::carry_player; the Island forklift, #73).
    if !player.noclip && player.body.physics == Physics::Walking {
        if tnmmode::active() {
            tnmtriggers::player_footing(cx.level, cx.movers, player.body.location, params.radius, params.height);
        }
        let was = player.body.location;
        let turn = movers::carry_player(cx.level, cx.movers, &mut player.body.location, params.radius, params.height);
        // The ride is a move like any other: the level's walls stop it (a vent grate on its hinge never pushes
        // the player through the shaft wall).
        if was != player.body.location {
            let ext = DVec3::new(params.radius, params.radius, params.height);
            let h = cx.level.collision.trace(was, player.body.location, ext);
            if h.fraction < 1.0 {
                let d = player.body.location - was;
                let back = (h.fraction - 0.5 / d.length().max(1e-3)).max(0.0);
                player.body.location = was + d * back;
            }
        }
        if env_on!("DXVIEW_CARRYLOG") && was != player.body.location {
            println!("CARRY {:.1},{:.1},{:.1} -> {:.1} (turn {turn:.3})", was.x, was.y, was.z, player.body.location.z);
        }
        if turn != 0.0 && !free_cam {
            cam.yaw -= turn as f32;
        }
    }
    player.body.bumped.clear();
    let dt = test.dt.unwrap_or((cx.time.delta_secs_f64()).min(0.1));
    // Reaching for a ledge, where the overhaul lets him.
    if theirs
        && !player.swimming
        && carried_mass <= 0.0
        && cx.weapons.corpse.is_none()
        && player.body.physics == Physics::Falling
        && cx.keys.pressed(KeyCode::Space)
        && !mantle::active()
    {
        let st = stance(player, &params, player.body.velocity);
        mantle::start_if(&world, player.body.location, &params, fwd, || scripts::vitals::climbs(ph, &st).unwrap_or(false));
    }
    WALKING.store(params.walking, std::sync::atomic::Ordering::Relaxed);
    let (landed, jump, was_walking) = move_body(cx, &world, &w, player, &params, dt, jump, carried_mass, carry_limit);
    {
        let body = &mut player.body;
        crate::radish::lock_plane(&mut body.location, &mut body.velocity);
    }
    swim_state(player, &world, &params, w.wish, cam.pitch, dt);
    if env_on!("DXVIEW_POSLOG") {
        let l = player.body.location;
        println!("POS {:.1} {:.1},{:.1},{:.1} {:?}", cx.time.elapsed_secs(), l.x, l.y, l.z, player.body.physics);
    }
    let fell = theirs && landed.is_some_and(|vz| {
        let st = stance(player, &params, DVec3::new(player.body.velocity.x, player.body.velocity.y, vz));
        ph.by_rules("fell", DVec3::new(0.0, 0.0, -1.0), |ph| scripts::vitals::landed(ph, &st))
    });
    jump_and_land(cx.level, player, ph, &params, jump && !theirs, was_walking, landed, fell);
    place_view(cx, player, tf, decos, &params, &w, dt, z_before, shake_vert);
}

/// What he stands on: "Water", or the floor's texture group.
fn floor_of<'a>(cx: &'a FlyCx, player: &Player) -> &'a str {
    let lvl = cx.level;
    let foot = player.body.location - DVec3::new(0.0, 0.0, player.params.height - 2.0);
    if matches!(lvl.zone_water.get(lvl.collision.zone_at(foot).max(0) as usize), Some(Some(_))) {
        return "Water";
    }
    lvl.floor_group(player.body.location.to_array(), player.params.height * 2.0).unwrap_or("")
}

/// Radish Adventure (Trestkon.PlayerWalking.ProcessMove with bplatformer): left / right on screen walks that way,
/// turning him round; forward (held) jumps; no strafing or mouse look. True = jump.
pub(crate) fn platform_wish(cx: &FlyCx, w: &mut Walk, tf: &mut Mut<Transform>, cam: &mut Mut<FlyCam>) -> bool {
    let keys = cx.keys;
    if let Some(y) = crate::radish::take_facing() {
        cam.yaw = (-y - std::f64::consts::FRAC_PI_2) as f32;
    }
    let mut x = (keys.pressed(KeyCode::KeyD) as i32 - keys.pressed(KeyCode::KeyA) as i32) as f32;
    let mut up = keys.pressed(KeyCode::KeyW);
    if let Some(a) = gamepad::move_axes() {
        if a.x.abs() > 0.2 {
            x = a.x;
        }
        up |= a.y > 0.5;
    }
    let (turn, speed, jump) = crate::radish::steer(x, up);
    if turn {
        cam.yaw += std::f32::consts::PI;
    }
    cam.pitch = 0.0;
    tf.rotation = Quat::from_rotation_y(cam.yaw);
    let f = tf.forward().as_vec3();
    let r = tf.right().as_vec3();
    w.f = f;
    w.r = r;
    w.fu = DVec3::new(f.x as f64, f.z as f64, 0.0);
    w.ru = DVec3::new(r.x as f64, r.z as f64, 0.0);
    w.wish = w.fu * speed as f64;
    w.stick_walk = None;
    jump
}

/// WASD and the pad's left stick on the ground plane in Unreal space (the free third-person camera's axes when on).
pub(crate) fn walk_wish(cx: &FlyCx, test: TestIn, tf: &Transform, free_cam: bool) -> Walk {
    let keys = cx.keys;
    // Walk: WASD on the ground plane in Unreal space, Space jumps, Shift walks slowly.
    // (Free third-person camera: relative to the camera.)
    let (f, r) = if free_cam {
        let (oy, op) = thirdperson::orbit();
        let q = Quat::from_rotation_y(oy) * Quat::from_rotation_x(op);
        (q * Vec3::NEG_Z, q * Vec3::X)
    } else {
        (tf.forward().as_vec3(), tf.right().as_vec3())
    };
    let (fu, ru) = (
        DVec3::new(f.x as f64, f.z as f64, 0.0),
        DVec3::new(r.x as f64, r.z as f64, 0.0),
    );
    let mut wish = DVec3::ZERO;
    if keys.pressed(KeyCode::KeyW) || test.forward {
        wish += fu;
    }
    if keys.pressed(KeyCode::KeyS) {
        wish -= fu;
    }
    if keys.pressed(KeyCode::KeyD) {
        wish += ru;
    }
    if keys.pressed(KeyCode::KeyA) {
        wish -= ru;
    }
    let mut wish = wish.normalize_or_zero();
    // The gamepad's left stick: analog direction. A light push walks and a full push runs, whatever Always
    // Run says (gamepad.rs WALK_PUSH); the stick doesn't press the Walk key.
    let mut stick_walk = None;
    if let Some(a) = gamepad::move_axes() {
        if !crate::inventory_screen::screen_open() && !crate::consys::third_person() {
            wish = (fu * a.y as f64 + ru * a.x as f64).normalize_or_zero();
            stick_walk = Some(a.length() < gamepad::WALK_PUSH);
        }
    }
    Walk { f, r, fu, ru, wish, stick_walk, drone: false }
}

/// Free third-person camera: JC turns to face the way he moves, or where the camera looks while aiming or
/// shooting (quickly, so the shot leaves the way he faces); his view pitch is the camera's.
pub(crate) fn face_free_cam(cx: &FlyCx, w: &Walk, tf: &mut Mut<Transform>, cam: &mut Mut<FlyCam>, roll: f32) {
    let (keys, mouse) = (cx.keys, cx.mouse);
    let wish = w.wish;
    let dt = cx.time.delta_secs().min(0.1);
    let (oy, op) = thirdperson::orbit();
    let aim_keys = keys.pressed(KeyCode::KeyZ) || keys.pressed(KeyCode::BracketLeft) || crate::aimmode::ads() > 0.3;
    let fired = mouse.pressed(MouseButton::Left)
        && cx.weapons.held.as_ref().is_some_and(|h| !h.stats.item);
    let carrying_now = carry::carrying();
    let face_cam = thirdperson::facing_camera(aim_keys, fired && !carrying_now, dt);
    let target = if face_cam {
        Some((oy, 22.0))
    } else if wish.length_squared() > 1e-6 {
        // FlyCam yaw: forward = (-sin yaw, -cos yaw) in Unreal x / y.
        Some(((-wish.x).atan2(-wish.y) as f32, 9.0))
    } else {
        None
    };
    if let Some((ty, rate)) = target {
        let d = (ty - cam.yaw + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI;
        cam.yaw += d * (dt * rate).min(1.0);
    }
    cam.pitch = op.clamp(-1.3, 1.2);
    tf.rotation = Quat::from_rotation_y(cam.yaw) * Quat::from_rotation_x(cam.pitch) * Quat::from_rotation_z(-roll);
}

/// AugDrone: the keys fly the drone (forward / strafe along the view, Jump / Duck up and down) and the player
/// stands frozen (PlayerWalking.ProcessMove: Velocity = 0).
pub(crate) fn drone_step(cx: &FlyCx, w: &mut Walk, player: &mut ResMut<Player>) {
    let keys = cx.keys;
    let drone = augdisplay::drone_flying();
    if crate::downed::is_down() || crate::guided::flying() {
        // Downed (multiplayer), or off with a rocket: he can't get anywhere.
        w.wish = DVec3::ZERO;
        player.body.velocity.x = 0.0;
        player.body.velocity.y = 0.0;
    }
    if drone {
        let (f, r) = (w.f, w.r);
        let fw = DVec3::new(f.x as f64, f.z as f64, f.y as f64);
        let rt = DVec3::new(r.x as f64, r.z as f64, r.y as f64);
        let ax = |a: KeyCode, b: KeyCode| (keys.pressed(a) as i32 - keys.pressed(b) as i32) as f64;
        let v = fw * ax(KeyCode::KeyW, KeyCode::KeyS) + rt * ax(KeyCode::KeyD, KeyCode::KeyA)
            + DVec3::Z * ax(KeyCode::Space, KeyCode::KeyC);
        augdisplay::drone_input(v.normalize_or_zero());
        w.wish = DVec3::ZERO;
        player.body.velocity.x = 0.0;
        player.body.velocity.y = 0.0;
    }
    w.drone = drone || crate::guided::flying();
    // The Nameless Mod's AugBot (Trestkon.ProcessMove with bdominatingbot): the keys drive the robot along the
    // view (a hovering one also up / down), the player is frozen.
    if crate::tnmaugs::dominating() {
        let (f, r) = (w.f, w.r);
        let ax = |a: KeyCode, b: KeyCode| (keys.pressed(a) as i32 - keys.pressed(b) as i32) as f64;
        let v = if crate::tnmaugs::bot_hovers() {
            let fw = DVec3::new(f.x as f64, f.z as f64, f.y as f64);
            let rt = DVec3::new(r.x as f64, r.z as f64, r.y as f64);
            fw * ax(KeyCode::KeyW, KeyCode::KeyS) + rt * ax(KeyCode::KeyD, KeyCode::KeyA)
                + DVec3::Z * ax(KeyCode::Space, KeyCode::KeyC)
        } else {
            w.fu * ax(KeyCode::KeyW, KeyCode::KeyS) + w.ru * ax(KeyCode::KeyD, KeyCode::KeyA)
        };
        crate::tnmaugs::bot_input(v.normalize_or_zero());
        w.wish = DVec3::ZERO;
        player.body.velocity = DVec3::ZERO;
        w.drone = true;
    }
}

/// PlayerSwimming.PlayerMove: aForward along the full view direction, strafe, and Jump/Duck as aUp, at
/// 0.2 / 0.1 / 0.1 of the raw axes (forward tops the 0.3 x AccelRate clamp, the others nearly reach it).
pub(crate) fn swim_wish(cx: &FlyCx, test: TestIn, w: &mut Walk, player: &Player) {
    let keys = cx.keys;
    let swim_up =
        (keys.pressed(KeyCode::Space) as i32 - keys.pressed(KeyCode::KeyC) as i32) as f64;
    if player.swimming && !w.drone {
        let f = w.f;
        let x = DVec3::new(f.x as f64, f.z as f64, f.y as f64).normalize_or_zero();
        let mut fwd_in = 0.0;
        if keys.pressed(KeyCode::KeyW) || test.forward {
            fwd_in += 1.0;
        }
        if keys.pressed(KeyCode::KeyS) {
            fwd_in -= 1.0;
        }
        let mut side = 0.0;
        if keys.pressed(KeyCode::KeyD) {
            side += 1.0;
        }
        if keys.pressed(KeyCode::KeyA) {
            side -= 1.0;
        }
        // The pad's or the touch stick (they move by a vector, not by keys: without this nothing swam by stick).
        if let Some(a) = gamepad::move_axes() {
            if !crate::inventory_screen::screen_open() && !crate::consys::third_person() {
                (fwd_in, side) = (a.y as f64, a.x as f64);
            }
        }
        let w3 = x * fwd_in + w.ru.normalize_or_zero() * side * 0.83 + DVec3::Z * swim_up * 0.83;
        w.wish = if w3.length() > 1.0 {
            w3.normalize()
        } else {
            w3
        };
    }
}

/// Ladders: touching one, pushing into it climbs (Grab Ladders: Use takes hold, Jump pushes off); walking away
/// or off the side lets go.
pub(crate) fn ladder_step(cx: &FlyCx, w: &mut Walk, player: &mut ResMut<Player>, tf: &Transform, pitch: f32) {
    let (keys, mouse) = (cx.keys, cx.mouse);
    let mut wish = w.wish;
    let c = player.body.location;
    let (r, hh) = (player.params.radius, player.params.height);
    let ladder = cx
        .level
        .ladders
        .iter()
        .filter(|l| l.touches([c.x, c.y, c.z], r, hh, 4.0))
        .max_by(|a, b| {
            let da =
                (c.x * a.normal[0] + c.y * a.normal[1] + c.z * a.normal[2] - a.dist).abs();
            let db =
                (c.x * b.normal[0] + c.y * b.normal[1] + c.z * b.normal[2] - b.dist).abs();
            db.total_cmp(&da)
        });
    if env_on!("DXVIEW_LADDERLOG") {
        println!(
            "LADDER touch={} phys={:?} loc={:.1?} wish={:.2?}",
            ladder.is_some(),
            player.body.physics,
            c,
            wish
        );
    }
    match ladder {
        Some(l) => {
            // The face's normal points out of the ladder; toward the player side.
            let mut n = DVec3::new(l.normal[0], l.normal[1], 0.0).normalize_or_zero();
            if (c.x * l.normal[0] + c.y * l.normal[1] + c.z * l.normal[2] - l.dist) < 0.0 {
                n = -n;
            }
            let into = wish.dot(-n);
            let climbing = player.body.physics == Physics::Climbing;
            // Enhancement "Grab Ladders": Use takes hold, Jump lets go (pushing off), and on the ladder
            // forward / back climb up / down; otherwise walking into one does nothing special.
            let grab = setting!("LadderGrab") > 0.5;
            frobui::LADDER_GRAB.store(grab && !climbing, std::sync::atomic::Ordering::Relaxed);
            if grab && !climbing {
                if mouse.just_pressed(MouseButton::Right) {
                    player.body.physics = Physics::Climbing;
                    player.body.velocity = DVec3::ZERO;
                }
            } else if grab && keys.just_pressed(KeyCode::Space) {
                player.body.physics = Physics::Falling;
                player.body.velocity = n * 180.0 + DVec3::Z * 160.0;
                wish = DVec3::ZERO;
            } else if grab {
                let looking_down = pitch < -0.35;
                let vertical = into * if looking_down { -1.0 } else { 1.0 };
                // Keep some of the push into it so you step off at the top; pulling back doesn't leave.
                let flat = wish - (-n) * if into > 0.0 { into * 0.7 } else { into };
                wish = flat + DVec3::Z * vertical;
            } else if into > 0.3 || (climbing && wish.length_squared() > 0.0) {
                let looking_down = pitch < -0.35;
                let vertical = if into > 0.3 {
                    into * if looking_down { -1.0 } else { 1.0 }
                } else {
                    0.0
                };
                // Sideways/back movement stays as it is; pushing into the ladder turns into climbing.
                // Keep a little of the push toward the ladder so you step off onto the ledge at the top.
                let flat = wish - (-n) * into.max(0.0) * 0.7;
                wish = flat + DVec3::Z * vertical;
                player.body.physics = Physics::Climbing;
            } else if climbing && wish.length_squared() == 0.0 {
                // Hold still on the ladder.
            }
        }
        None => {
            frobui::LADDER_GRAB.store(false, std::sync::atomic::Ordering::Relaxed);
            if player.body.physics == Physics::Climbing {
                player.body.physics = Physics::Falling;
            }
            ladder_grab_aimed(cx, player, tf, c, r, hh);
        }
    }
    frobui::LADDER_HELD.store(player.body.physics == Physics::Climbing, std::sync::atomic::Ordering::Relaxed);
    w.wish = wish;
}

/// Grab Ladders: "Climb Ladder" is highlighted (in reach along the view, not yet touching): Use steps up to it and
/// takes hold.
pub(crate) fn ladder_grab_aimed(cx: &FlyCx, player: &mut ResMut<Player>, tf: &Transform, c: DVec3, r: f64, hh: f64) {
    if setting!("LadderGrab") > 0.5
        && frobui::LADDER_AIM.load(std::sync::atomic::Ordering::Relaxed)
        && cx.mouse.just_pressed(MouseButton::Right)
    {
        let fv = tf.forward().as_vec3();
        let dir = DVec3::new(fv.x as f64, fv.z as f64, fv.y as f64).normalize_or_zero();
        let eye_ue = dx_level::bevy_to_ue(tf.translation.to_array());
        let eye = DVec3::new(eye_ue[0] as f64, eye_ue[1] as f64, eye_ue[2] as f64);
        let hit = cx.level.ladders.iter().filter_map(|l| {
            let n = DVec3::from_array(l.normal);
            let den = n.dot(dir);
            if den.abs() < 1e-4 {
                return None;
            }
            let t = (l.dist - n.dot(eye)) / den;
            (t > 0.0 && t < 112.0 && l.touches((eye + dir * t).to_array(), 0.0, 0.0, 1.0)).then_some((t, n, l))
        }).min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((t, n, l)) = hit {
            let p = eye + dir * t;
            let n = if n.dot(c - p) < 0.0 { -n } else { n };
            let nf = DVec3::new(n.x, n.y, 0.0).normalize_or_zero();
            let mut to = DVec3::new(p.x, p.y, c.z) + nf * (r + 1.0);
            // Not below the ladder's foot or above its top.
            let (zlo, zhi) = l.points.iter().fold((f64::MAX, f64::MIN), |a, q| (a.0.min(q[2]), a.1.max(q[2])));
            to.z = to.z.clamp(zlo + hh, (zhi + hh).max(zlo + hh));
            let world = cx.world();
            if imsim_core::movement::CollisionWorld::trace(&world, c, to, DVec3::new(r, r, hh)).fraction >= 1.0 {
                player.body.location = to;
                player.body.physics = Physics::Climbing;
                player.body.velocity = DVec3::ZERO;
            }
        }
    }
}

/// Crouching (HandleWalking, Toggle Crouch, SetBasedPawnSize to 16 and back when there's room to stand).
/// Returns the standing height and its height-to-eye gap.
pub(crate) fn crouch_step(
    cx: &FlyCx,
    test: TestIn,
    world: &actors::SwimWorld,
    drone: bool,
    legless: bool,
    player: &mut ResMut<Player>,
) -> (f64, f64) {
    let keys = cx.keys;
    let test_crouch = test.crouch;
    // PlayerSwimming.BeginState: SetBasedPawnSize(radius, 16) - swimming is the crouched size.
    let mut duck_key = (keys.pressed(KeyCode::KeyC) && !drone) || test_crouch;
    // DeusExPlayer.HandleWalking with bToggleCrouch: a press latches crouching on, the next press-and-release
    // turns it off. Swimming clears it (PlayerSwimming.BeginState).
    // (An overhaul may have the Walk key end it.)
    let up = their!("bAutoUncrouch") && keys.just_pressed(KeyCode::ShiftLeft) && !crate::settings::always_run() && !drone;
    if player.swimming || up {
        player.crouch_on = false;
        player.was_crouch_on = false;
        player.last_duck = false;
        player.duck_btn &= !up;
    } else if crate::settings::toggle_crouch() {
        // Key events drive bDuck; between them it keeps its value (including the forced 1 below).
        if keys.just_pressed(KeyCode::KeyC) && !drone {
            player.duck_btn = true;
        }
        if keys.just_released(KeyCode::KeyC) {
            player.duck_btn = false;
        }
        let mut b_duck = player.duck_btn || test_crouch;
        if !player.crouch_on && !player.was_crouch_on && b_duck {
            player.crouch_on = true;
        } else if player.crouch_on && !player.was_crouch_on && !b_duck {
            player.was_crouch_on = true;
        } else if player.crouch_on && player.was_crouch_on && !b_duck && player.last_duck {
            player.crouch_on = false;
            player.was_crouch_on = false;
        }
        if player.crouch_on {
            b_duck = true;
            player.duck_btn = true;
        }
        player.last_duck = b_duck;
        duck_key = b_duck;
    } else {
        player.crouch_on = false;
        player.was_crouch_on = false;
    }
    // (Downed in multiplayer: on the floor.)
    let want_duck = duck_key || legless || player.swimming || crate::downed::is_down() || crate::tnmaugs::aimbot_duck();
    // Traced against the original: ducking lowers the body by 27 (47.5 -> 20.5 tall) and the eye settles at 13, 7.5
    // under the top as when standing. Swimming keeps the 16 of PlayerSwimming.BeginState (not traced yet).
    let duck_h = if player.swimming { 16.0 } else { 20.5 };
    let (stand_h, stand_eye) = (player.stand_height, player.stand_eye);
    let delta_eye = stand_h - stand_eye;
    if (want_duck || player.force_duck) && !player.crouched {
        player.crouched = true;
        player.body.location.z -= stand_h - duck_h;
        player.params.height = duck_h;
        player.eye_height = duck_h - delta_eye;
    }
    if player.crouched {
        // Is there room to stand up? Trace up to twice the standing height from the feet.
        let loc = player.body.location;
        let top = DVec3::new(loc.x, loc.y, loc.z - duck_h + 2.0 * stand_h);
        let r = player.params.radius;
        player.force_duck = imsim_core::movement::CollisionWorld::trace(
            world,
            loc,
            top,
            DVec3::new(r, r, 1.0),
        )
        .fraction
            < 1.0;
        if !want_duck && !player.force_duck {
            player.crouched = false;
            player.body.location.z += stand_h - duck_h;
            player.params.height = stand_h;
            player.eye_height = stand_eye;
        }
    }
    (stand_h, delta_eye)
}

/// Leaning (DeusExPlayer.PlayerWalking.ProcessMove): Q/E while standing still slides the body sideways up to 40
/// units (if there's room and floor), lowers it a little, and rolls the view; letting go eases back.
pub(crate) fn lean_step(
    cx: &FlyCx,
    test: TestIn,
    world: &actors::SwimWorld,
    w: &Walk,
    stand_h: f64,
    delta_eye: f64,
    player: &mut ResMut<Player>,
) {
    let (keys, time, ru) = (cx.keys, cx.time, w.ru);
    let input =
        (keys.pressed(KeyCode::KeyE) as i32 - keys.pressed(KeyCode::KeyQ) as i32) as f64;
    let forward_held =
        keys.pressed(KeyCode::KeyW) || keys.pressed(KeyCode::KeyS) || test.forward;
    let can_lean = player.body.velocity.truncate().length() < 10.0
        && !forward_held
        && player.body.physics == Physics::Walking;
    let right = DVec3::new(ru.x, ru.y, 0.0).normalize_or_zero();
    let dtl = test.dt.unwrap_or(time.delta_secs_f64().min(0.1));
    let r = player.params.radius;
    let h = player.params.height;
    let try_move = |from: DVec3, by: f64| -> Option<DVec3> {
        let to = from + right * by;
        let ext = DVec3::new(r, r, h);
        let blocked = imsim_core::movement::CollisionWorld::trace(world, from, to, ext)
            .fraction
            < 1.0;
        let floor = imsim_core::movement::CollisionWorld::trace(
            world,
            to,
            to - DVec3::new(0.0, 0.0, h),
            ext,
        )
        .fraction
            < 1.0;
        (!blocked && floor).then_some(to)
    };
    if setting!("SmoothLean") > 0.5 {
        // Enhancement (Smooth Leaning): eases in and out instead of the fixed 80 units/s slide, works while
        // crouch-walking, and where the body can't slide any further (a wall at the corner) the eyes go on
        // as far as there's room for them, so you can peek past it.
        let crouch_ok = player.crouched
            && player.body.velocity.truncate().length() < 130.0
            && player.body.physics == Physics::Walking;
        let target = if can_lean || crouch_ok { input * 40.0 } else { 0.0 };
        let total = player.lean + player.peek;
        let mut want = total + (target - total) * (1.0 - (-9.0 * dtl).exp());
        if (target - want).abs() < 0.3 {
            want = target;
        }
        let step = want.clamp(-40.0, 40.0) - player.lean;
        if step.abs() > 1e-6 {
            let loc = player.body.location;
            let moved = try_move(loc, step).map(|to| (to, step)).or_else(|| try_move(loc, step * 0.5).map(|to| (to, step * 0.5)));
            if let Some((to, by)) = moved {
                player.body.location = to;
                player.lean += by;
            }
        }
        let rest = want - player.lean;
        player.peek = if rest.abs() > 0.1 && target != 0.0 {
            let eye = player.body.location + DVec3::new(0.0, 0.0, player.eye_height);
            let f = imsim_core::movement::CollisionWorld::trace(world, eye, eye + right * rest, DVec3::splat(5.0)).fraction;
            rest * (f - 0.05).max(0.0)
        } else if target == 0.0 {
            rest * (-9.0 * dtl).exp()
        } else {
            0.0
        };
        if player.peek.abs() < 0.1 {
            player.peek = 0.0;
        }
        if player.lean.abs() < 0.1 && target == 0.0 {
            player.lean = 0.0;
        }
    } else if can_lean && input != 0.0 {
        player.peek = 0.0;
        let alpha = 40.0 * input * 2.0 * dtl;
        if (player.lean + alpha).abs() < 40.0 {
            if let Some(to) = try_move(player.body.location, alpha) {
                player.body.location = to;
                player.lean += alpha;
            }
        } else {
            player.lean = input * 40.0;
        }
    } else if player.lean != 0.0 {
        let prev = player.lean;
        let a = (7.0 * dtl).clamp(0.001, 0.9);
        player.lean *= 1.0 - a;
        if player.lean.abs() < 1.0 {
            player.lean = 0.0;
        }
        if let Some(to) = try_move(player.body.location, -(prev - player.lean)) {
            player.body.location = to;
        }
    }
    // SetBasedPawnSize(radius, default height - |lean| / 3), feet kept on the floor.
    if !player.crouched {
        let want = stand_h - player.lean.abs() / 3.0;
        let d = player.params.height - want;
        if d.abs() > 1e-6 {
            player.body.location.z -= d;
            player.params.height = want;
            player.eye_height = want - delta_eye;
        }
    }
}

/// This frame's movement parameters: perks, augs, carried weight, wounds, aiming, sprint / walk and swim speed.
pub(crate) fn move_params(cx: &FlyCx, w: &Walk, player: &Player, carried_mass: f64, leg_speed: f64) -> MoveParams {
    let (keys, time, weapons_res, carrying) = (cx.keys, cx.time, cx.weapons, cx.carrying);
    let (wish, stick_walk) = (w.wish, w.stick_walk);
    let mut params = player.params.clone();
    // perk Sprinter (GetCurrentGroundSpeed): x PerkValue with empty hands and nothing carried, before AugSpeed.
    if let Some(v) = crate::perks::value_if("PerkSprinter") {
        if weapons_res.held.is_none() && carried_mass <= 0.0 && weapons_res.corpse.is_none() {
            params.ground_speed *= v as f64;
        }
    }
    // AugSpeed: GroundSpeed and JumpZ x LevelValue while active.
    if let Some(v) = crate::abilities::aug("AugSpeed") {
        params.ground_speed *= v as f64;
        params.jump_z *= v as f64;
    }
    // The Nameless Mod's lollerskates (Trestkon.GetCurrentGroundSpeed: Default.GroundSpeed x 17).
    if crate::tnmitems::skating() {
        params.ground_speed = player.params.ground_speed * 17.0;
    }
    // A zone with its own gravity (The Nameless Mod's gravity zones and fan shafts; altergravzone.ActorEntered:
    // AirControl x4 there).
    if crate::tnmmode::active() {
        // Legendary weapons in hand: Fleeting is a fifth faster on foot, Quaking steers four times better in the air.
        let held = crate::legendary::held();
        if crate::legendary::has(held, crate::legendary::att::FLEETING) {
            params.ground_speed *= 1.2;
        }
        if crate::legendary::has(held, crate::legendary::att::QUAKING) {
            params.air_control *= 4.0;
        }
        if let Some(g) = crate::zones::gravity_at(cx.level, player.body.location) {
            params.gravity = g;
            params.air_control *= 4.0;
        }
    }
    // Radish Adventure: jumpz 600 and full air control.
    if crate::radish::active() {
        params.jump_z = 600.0;
        params.air_control = 1.0;
    }
    params.ground_speed = (params.ground_speed - carried_mass * 2.0).max(40.0);
    // Carrying a body (POVCorpse, Mass 40) costs Mass * 3 of speed.
    if weapons_res.corpse.is_some() {
        params.ground_speed = (params.ground_speed - 40.0 * 3.0).max(100.0);
    }
    // Dragging a body (Posable Bodies): a slow, heavy walk.
    if crate::ragdoll::dragging() {
        params.ground_speed *= 0.5;
    }
    // Wounded legs and torso slow you down; with no legs you crawl.
    params.ground_speed *= leg_speed;
    // Modern Aiming: walking pace down the sights.
    params.ground_speed *= crate::aimmode::speed_mult();
    if crate::stamina::enabled() {
        // Sprint (stamina.rs): the run pace is the normal pace; Walk held (or the pad's stick click) sprints.
        let can = !player.crouched
            && !player.swimming
            && player.body.physics == Physics::Walking
            && wish.length() > 0.1
            && carrying.held.is_none()
            && weapons_res.corpse.is_none()
            && !crate::ragdoll::dragging();
        let sprint = crate::stamina::tick(time.delta_secs(), keys.pressed(KeyCode::ShiftLeft), can);
        // A light push of the pad's stick walks.
        if player.crouched || stick_walk == Some(true) {
            params.walking = true;
        } else if sprint {
            params.ground_speed *= crate::stamina::SPRINT_MULT;
        }
    } else {
        // A stick push decides. Otherwise Always Run: Shift walks; off, you walk unless Shift is held.
        let walk_key = stick_walk.unwrap_or_else(|| keys.pressed(KeyCode::ShiftLeft) != !crate::settings::always_run());
        if walk_key || player.crouched {
            // bIsWalking: calcVelocity holds speed and acceleration to 30% (and eases down to it).
            params.walking = true;
        }
    }
    // WaterSpeed = Default.WaterSpeed x SkillSwimming (untrained 1.0), at the walking pace: PlayerSwimming's
    // PlayerTick sets bIsWalking = True every frame, and calcVelocity holds a walking player to 30% (#39).
    params.water_speed = player.params.water_speed * crate::abilities::skill("SkillSwimming") as f64;
    if player.swimming {
        params.walking = true;
    }
    params
}

/// Mantling, then the physics steps at up to 120 Hz, pushing back out of pawns a carried object would be inside.
/// Returns (the falling speed on landing, whether the jump was made, walking before the steps).
pub(crate) fn move_body(
    cx: &FlyCx,
    world: &actors::SwimWorld,
    w: &Walk,
    player: &mut ResMut<Player>,
    params: &MoveParams,
    dt: f64,
    jump: bool,
    carried_mass: f64,
    carry_limit: f64,
) -> (Option<f64>, bool, bool) {
    let (keys, blockers, level, carrying) = (cx.keys, cx.blockers, cx.level, cx.carrying);
    let (wish, fu) = (w.wish, w.fu);
    let steps = (dt / (1.0 / 120.0)).ceil().max(1.0) as usize;
    let mut landed = None;
    // A carried object can't be shoved into people: it's held in front at chest height, and we stop where it
    // would run into a pawn.
    let held = carrying.held.as_ref().map(|h| (h.radius, h.height));
    let pawns: Vec<dx_level::collision::Cylinder> = if held.is_some() {
        blockers
            .list
            .iter()
            .filter(|c| {
                c.radius > 0.0
                    && unreal_pkg::props::find(&level.actors[c.actor].props, "GroundSpeed")
                        .is_some()
            })
            .copied()
            .collect()
    } else {
        Vec::new()
    };
    let was_walking = player.body.physics == Physics::Walking;
    // Enhancement (Mantling, mantle.rs): Jump at a ledge climbs it; while climbing nothing else moves you.
    let mut climbing = false;
    if crate::mantle::active() {
        if player.swimming || player.noclip {
            crate::mantle::cancel();
        } else if let Some((pos, done)) = crate::mantle::step(dt) {
            player.body.location = pos;
            player.body.velocity = DVec3::ZERO;
            player.body.physics = if done { Physics::Walking } else { Physics::Falling };
            climbing = true;
        }
    } else if crate::mantle::on()
        && !player.crouched
        && !player.swimming
        && !w.drone
        && carried_mass <= carry_limit
        && (jump
            || (keys.pressed(KeyCode::Space)
                && player.body.physics == Physics::Falling
                && player.body.velocity.z < 250.0))
    {
        let fwd = if wish.length_squared() > 0.1 { wish } else { fu.normalize_or_zero() };
        if crate::mantle::try_start(world, player.body.location, params, fwd) {
            climbing = true;
        }
    }
    let jump = jump && !climbing;
    if let Some(v) = ai::take_stomp_kick() {
        player.body.velocity = v;
        player.body.physics = Physics::Falling;
    }
    for i in 0..if climbing { 0 } else { steps } {
        let vz = player.body.velocity.z;
        player
            .body
            .tick(world, params, wish, jump && i == 0, dt / steps as f64);
        if player.body.landed_speed.is_some() {
            landed = Some(vz);
            if let Some(on) = player.body.landed_on.take() {
                ai::stomp(on, vz, player.body.velocity);
            }
        }
        if let Some((hr, hh)) = held {
            carry_push_out(world, player, params, fu, hr, hh, &pawns);
        }
    }
    (landed, jump, was_walking)
}

/// Push back out of any pawn the carried object would be inside (walking, turning, or a pawn stepping into it).
pub(crate) fn carry_push_out(
    world: &actors::SwimWorld,
    player: &mut ResMut<Player>,
    params: &MoveParams,
    fu: DVec3,
    hr: f64,
    hh: f64,
    pawns: &[dx_level::collision::Cylinder],
) {
    let fwd = DVec3::new(fu.x, fu.y, 0.0).normalize_or_zero();
    let box_at = player.body.location
        + DVec3::new(0.0, 0.0, params.height / 2.0)
        + fwd * (0.5 * params.radius + hr);
    let mut push = DVec3::ZERO;
    for c in pawns {
        if (box_at.z - c.center.z).abs() >= c.height + hh {
            continue;
        }
        let d = DVec3::new(box_at.x - c.center.x, box_at.y - c.center.y, 0.0);
        let overlap = c.radius + hr - d.length();
        if overlap > 0.0 {
            let dir = if d.length_squared() > 1e-6 {
                d.normalize()
            } else {
                -fwd
            };
            push += dir * (overlap + 0.5);
        }
    }
    if push.length_squared() > 0.0 {
        let loc = player.body.location;
        let r = params.radius;
        let h = imsim_core::movement::CollisionWorld::trace(
            world,
            loc,
            loc + push,
            DVec3::new(r, r, params.height),
        );
        player.body.location = loc + push * h.fraction;
        let into = player.body.velocity.dot(push.normalize());
        if into < 0.0 {
            player.body.velocity -= push.normalize() * into;
        }
    }
}

/// The jump sound, and landing: the view's landing dip, the landing footstep and fall damage.
pub(crate) fn jump_and_land(
    level: &Level,
    player: &mut ResMut<Player>,
    ph: &mut ResMut<ai::PlayerHealth>,
    params: &MoveParams,
    jump: bool,
    was_walking: bool,
    landed: Option<f64>,
    fell: bool,
) {
    // DeusExPlayer.DoJump: JumpSound (volume 1.5, bNoOverride, radius 1200, pitch 0.8..1).
    if jump && was_walking && player.body.physics == Physics::Falling && !player.noclip {
        sound::play_req(sound::Req {
            sound: travel::voice("DeusExSounds.Player.MaleJump"),
            pos: None,
            volume: 1.5,
            radius: 1200.0,
            pitch: 1.0 - 0.2 * sound::frand(),
            owner: sound::PLAYER,
            slot: sound::slot::MISC,
            no_override: true,
            min_gap: 0.0,
        });
    }
    if let Some(vz) = landed {
        player.view.landed(vz);
        // Human.PlayLanded plays a footstep.
        if !player.noclip && vz < -150.0 {
            dualsense::event(dualsense::Haptic::Land(((-vz as f32) - 150.0) / 600.0));
            let lvl = level;
            let feet = player.body.location - DVec3::new(0.0, 0.0, params.height - 2.0);
            let water = matches!(
                lvl.zone_water
                    .get(lvl.collision.zone_at(feet).max(0) as usize),
                Some(Some(_))
            );
            let (snd, _) = sound::footstep_sound(
                lvl.floor_group(player.body.location.to_array(), params.height * 2.0),
                water,
            );
            let vol = ((-vz as f32) / 180.0 + 0.2).clamp(0.0, 1.0) * 0.5;
            sound::play_owned(
                sound::PLAYER,
                sound::slot::INTERACT,
                &snd,
                None,
                vol,
                1500.0,
                1.0,
            );
        }
        // DeusExPlayer.Landed: falling faster than 700 hurts both legs (0.16 per unit/s over) and the torso (0.06).
        if vz < -700.0 && !player.noclip && !fell {
            // AugSpeed takes 15 x (level + 1) off each hit.
            let aug_reduce = crate::abilities::aug_level("AugSpeed")
                .map_or(0.0, |l| 15.0 * (l as f64 + 1.0))
                // The Nameless Mod's Legendary mode: a Quaking weapon in hand takes 45 more off.
                + if crate::legendary::has(crate::legendary::held(), crate::legendary::att::QUAKING) { 45.0 } else { 0.0 };
            let leg = (-0.16 * (vz + 700.0) - aug_reduce).max(0.0) as f32;
            let torso = (-0.06 * (vz + 700.0) - aug_reduce).max(0.0) as f32;
            ph.damage(leg, "fell", DVec3::new(0.0, -1.0, -1.0));
            ph.damage(leg, "fell", DVec3::new(0.0, 1.0, -1.0));
            ph.damage(torso, "fell", DVec3::new(0.0, 0.0, 1.0));
        }
    }
}

/// Bumped decorations get pushed, then the view bob (CheckBob / UpdateEyeHeight, swim bob) and the eye's place.
pub(crate) fn place_view(
    cx: &FlyCx,
    player: &mut ResMut<Player>,
    tf: &mut Mut<Transform>,
    decos: &mut Query<&mut Deco>,
    params: &MoveParams,
    w: &Walk,
    dt: f64,
    z_before: f64,
    shake_vert: f64,
) {
    let ru = w.ru;
    if !player.body.bumped.is_empty() {
        let b = &player.body;
        hanging::bumped(&b.bumped, b.location, b.intended_velocity, params.mass);
        actors::apply_pushes(
            &b.bumped,
            b.location,
            params.height,
            b.intended_velocity,
            cx.blockers,
            decos,
        );
    }
    let z_moved = player.body.location.z - z_before;
    let walking = player.body.physics == Physics::Walking;
    let (vel, eye_h) = (player.body.velocity, player.eye_height + shake_vert);
    player.view.update(
        dt,
        walking,
        vel,
        params.ground_speed,
        ru.normalize_or_zero(),
        eye_h,
        z_moved,
    );
    // DeusExPlayer.UpdateEyeHeight: a jolt (JoltView) bounces the eye while walking with view bob on.
    let jolt = crate::shake::take_jolt();
    if jolt != 0.0 && walking && player.view.bob != 0.0 {
        player.view.eye_height += jolt * 5.0;
    }
    if !crate::settings::head_bob() {
        player.view.walk_bob = DVec3::ZERO;
    }
    if player.swimming {
        player
            .view
            .swim_bob(cx.time.elapsed_secs_f64(), vel, ru.normalize_or_zero());
    }
    let l = player.body.location
        + player.view.camera_offset()
        + DVec3::new(ru.x, ru.y, 0.0).normalize_or_zero() * player.peek;
    let eye = ue_to_bevy([l.x as f32, l.y as f32, l.z as f32]);
    tf.translation = Vec3::from(eye);
}

/// Debug Mode's fly mode: WASD along the view, Space / Ctrl up and down, Shift x4.
pub(crate) fn noclip_fly(cx: &FlyCx, tf: &mut Mut<Transform>, cam: &FlyCam) {
    let keys = cx.keys;
    let fwd = tf.forward().as_vec3();
    let right = tf.right().as_vec3();
    let mut d = Vec3::ZERO;
    if keys.pressed(KeyCode::KeyW) {
        d += fwd;
    }
    if keys.pressed(KeyCode::KeyS) {
        d -= fwd;
    }
    if keys.pressed(KeyCode::KeyD) {
        d += right;
    }
    if keys.pressed(KeyCode::KeyA) {
        d -= right;
    }
    if keys.pressed(KeyCode::Space) {
        d += Vec3::Y;
    }
    if keys.pressed(KeyCode::ControlLeft) {
        d -= Vec3::Y;
    }
    let mult = if keys.pressed(KeyCode::ShiftLeft) {
        4.0
    } else {
        1.0
    };
    tf.translation += d.normalize_or_zero() * cam.speed * mult * cx.time.delta_secs();
}

/// PlayerSwimming's way in and out: start when the physics starts swimming; on surfacing (ZoneChange to a dry
/// zone) jump out onto a ledge in front if pushing up-and-forward while looking up (CheckWaterJump), stand up if
/// the feet are out or something is underfoot, else wait 0.7 s over deep water.
pub(crate) fn swim_state(
    player: &mut Player,
    world: &actors::SwimWorld,
    params: &MoveParams,
    wish: DVec3,
    pitch: f32,
    dt: f64,
) {
    use imsim_core::movement::CollisionWorld;
    if player.noclip {
        player.swimming = false;
        player.swim_out = None;
        return;
    }
    if !player.swimming {
        if player.body.physics == Physics::Swimming {
            player.swimming = true;
            player.swim_out = None;
        }
        return;
    }
    if player.body.physics == Physics::Swimming {
        player.swim_out = None;
        return;
    }
    let b = player.body.clone();
    let (r, h) = (params.radius, params.height);
    let look = DVec3::new(wish.x, wish.y, 0.0);
    // bUpAndOut = (X . Acceleration) > 0 && Acceleration.Z > 0 && ViewRotation.Pitch > 4096 (22.5 degrees).
    let up_and_out =
        wish.z > 0.0 && (pitch as f64) > 22.5f64.to_radians() && look.length_squared() > 1e-6;
    // Pawn.CheckWaterJump: a wall (not a pawn) right in front at body height, and clear space 1.1 x MaxStepHeight up.
    let water_jump = || {
        let dir = look.normalize_or_zero();
        let loc = b.location;
        let hit = world.trace(loc, loc + dir * r, DVec3::new(r, r, h));
        let pawn = hit.actor.is_some_and(|a| {
            world.0.blockers.get(a).is_some_and(|c| {
                unreal_pkg::props::find(&world.0.level.actors[c.actor].props, "GroundSpeed")
                    .is_some()
            })
        });
        if hit.fraction >= 1.0 || pawn {
            return false;
        }
        let start = loc + DVec3::Z * 1.1 * params.max_step_height;
        world
            .trace(start, start + dir * 2.0 * r, DVec3::ZERO)
            .fraction
            >= 1.0
    };
    let center_dry = world.water_at(b.location).is_none();
    let jump_out = up_and_out && center_dry && water_jump();
    let leave = if b.physics == Physics::Climbing {
        true
    } else if jump_out {
        player.body.velocity.z = 330.0 + 2.0 * r;
        true
    } else {
        match player.swim_out {
            None => {
                // Just surfaced.
                let feet = b.location - DVec3::Z * (h - 2.0);
                if world.water_at(feet).is_none()
                    || b.velocity.z > 160.0
                    || b.physics == Physics::Walking
                {
                    true
                } else if world
                    .trace(b.location, b.location - DVec3::Z * (h + 6.0), DVec3::ZERO)
                    .fraction
                    < 1.0
                {
                    true
                } else {
                    player.swim_out = Some(0.7);
                    false
                }
            }
            Some(t) => {
                let t = t - dt;
                player.swim_out = Some(t);
                t <= 0.0 && center_dry
            }
        }
    };
    if leave {
        player.swimming = false;
        player.swim_out = None;
    }
}
