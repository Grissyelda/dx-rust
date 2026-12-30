//! Enhancement: diegetic screens (setting DiegeticScreens, Interface group, off by default).
//!
//! Terminals and keypads are used in the world instead of on a screen cut out of it (after Doom 3 and Prey).
//! - Computers (personal, public, security, ATM): looking at a screen from close by brings it up (security terminals
//!   are opened with Use and the view eases in). The original computer UI - every window of it, rendered by
//!   computers.rs exactly as before - is drawn onto the monitor's glass by a UI camera rendering into an image.
//! - Keypads: the view eases in to the keypad and its own buttons are pressed with the mouse (the code also goes
//!   in from the number keys, as before); the pad's display shows the code and the result. The
//!   keypad window (menus.rs) runs the logic and sounds but isn't drawn.
//!
//! The terminals are our own models (terminals.rs, put in the originals' places when a level is read): each knows its
//! screen and buttons. A terminal still wearing another model (one spawned in play, or a level read before the setting
//! went on) opens the classic full-screen window.

use crate::{FlyCam, LevelRes, SkyCam};
use bevy::camera::RenderTarget;
use bevy::prelude::*;
use bevy::render::render_resource::TextureFormat;
use crate::terminals::Keys;
use glam::DVec3;
use std::sync::Mutex;

/// Live terminals (Terminals In The World = Live, the default; 2 = the older Zoom In): as Doom 3's in-world GUIs.
/// Looking at a computer's screen from close by brings it up where it stands - no camera move, no "Use" - and the
/// crosshair is its mouse: where the view's centre meets the screen is the cursor, Fire clicks, the weapon is
/// lowered meanwhile, and you keep walking and looking. Looking away for a moment (or walking off) puts it down.
/// Keypads are taken with Use and pressed with the crosshair and Fire, with the game going on round you. Typing in
/// a field (a login) holds the keys for the terminal until it's done.
pub fn live_mode() -> bool {
    enabled() && setting!("DiegeticScreens") < 1.5
}

/// How close a screen must be for the crosshair to work it (Unreal units: about Doom 3's reach, under the frob
/// distance), how long the crosshair may be off it before it's put down, and how far you may walk off.
const LIVE_REACH: f64 = 100.0;
const LIVE_LEAVE: f32 = 0.75;
const LIVE_FAR: f64 = 190.0;

/// A live terminal is up (its crosshair cursor, the game going on round it).
pub fn live() -> bool {
    SESSION.lock().ok().is_some_and(|s| s.as_ref().is_some_and(|s| s.live && s.phase != Phase::Closing))
}

/// A live terminal is up and the keys are free for walking (nothing is being typed into it).
pub fn live_free() -> bool {
    live() && !crate::computers::typing()
}

/// A live keypad is up (menus.rs: its window neither pauses the game nor frees the pointer).
pub fn live_keypad() -> bool {
    SESSION.lock().ok().is_some_and(|s| s.as_ref().is_some_and(|s| s.live && s.kind == Kind::Keypad && s.phase != Phase::Closing))
}

static ON_SCREEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The crosshair is on a live terminal's screen (hud.rs hides the crosshair: the screen draws its own cursor).
pub fn live_on_screen() -> bool {
    ON_SCREEN.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn enabled() -> bool {
    setting!("DiegeticScreens") > 0.5
}

/// The original terminal a placed actor is shown as on its own screen: its class's base terminal (computers::
/// base_class), only while it still wears that terminal's model (another model is another machine).
pub fn screen_class(a: &dx_level::actors::ActorInfo) -> Option<&'static str> {
    let base = crate::computers::base_class(&a.class)?;
    if base == a.class {
        return Some(base);
    }
    match unreal_pkg::props::find(&a.props, "Mesh") {
        Some(unreal_pkg::props::Value::Path(m)) if m.eq_ignore_ascii_case(&format!("DeusExDeco.{base}")) => Some(base),
        _ => None,
    }
}

/// A screen placed in the world (Unreal space).
#[derive(Clone, Copy, Debug)]
struct Rect3 {
    c: DVec3,
    right: DVec3,
    up: DVec3,
    n: DVec3,
    w: f64,
    h: f64,
    bl: DVec3,
}

impl Rect3 {
    /// A point of the screen by (u, v): 0..1 left to right, bottom to top.
    fn at(&self, u: f64, v: f64) -> DVec3 {
        self.bl + self.right * (self.w * u) + self.up * (self.h * v)
    }
    fn new(bl: DVec3, br: DVec3, tl: DVec3) -> Rect3 {
        let r = br - bl;
        let u = tl - bl;
        let right = r.normalize_or_zero();
        let up = (u - right * u.dot(right)).normalize_or_zero();
        let n = up.cross(right).normalize_or_zero();
        let (w, h) = (r.length(), u.dot(up));
        Rect3 { c: bl + right * w * 0.5 + up * h * 0.5, right, up, n, w, h, bl }
    }
    /// Where a ray meets the screen's plane, as (u, v): 0..1 left to right, top to bottom.
    fn hit(&self, o: DVec3, d: DVec3) -> Option<(f64, f64)> {
        let den = d.dot(self.n);
        if den.abs() < 1e-6 {
            return None;
        }
        let t = (self.c - o).dot(self.n) / den;
        if t <= 0.0 {
            return None;
        }
        let p = o + d * t - self.bl;
        let (x, y) = (p.dot(self.right), p.dot(self.up));
        Some((x / self.w, 1.0 - y / self.h))
    }
}

/// How far a terminal has moved from where the map put it (a computer saved a few units over its desk drops onto
/// it at the start: its screen has to go down with it).
fn shift_of(decos: &Query<&crate::actors::Deco>, mi: usize) -> DVec3 {
    decos.iter().find(|d| d.mesh_actor == mi).map_or(DVec3::ZERO, |d| d.body.location - d.start)
}

fn to_world(ma: &dx_level::actors::MeshActor, scale: f64, p: [f64; 3]) -> DVec3 {
    let ax = dx_level::actors::rotator_axes(ma.rotation);
    let v = [p[0] * scale, p[1] * scale, p[2] * scale];
    let mut o = [0.0f64; 3];
    for a in 0..3 {
        o[a] = ax[0][a] as f64 * v[0] + ax[1][a] as f64 * v[1] + ax[2][a] as f64 * v[2];
    }
    DVec3::new(ma.location[0] as f64 + o[0], ma.location[1] as f64 + o[1], ma.location[2] as f64 + o[2])
}

fn ue(v: Vec3) -> DVec3 {
    let e = dx_level::bevy_to_ue(v.to_array());
    DVec3::new(e[0] as f64, e[1] as f64, e[2] as f64)
}

fn bevy(p: DVec3) -> Vec3 {
    Vec3::from(dx_level::ue_to_bevy(p.as_vec3().to_array()))
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Phase {
    Opening,
    Active,
    Closing,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Computer,
    Keypad,
}

struct Session {
    kind: Kind,
    actor: usize,
    rect: Rect3,
    /// Keypads: the buttons on `rect`, and the display above (or beside) them.
    keys: Option<(Keys, Rect3)>,
    phase: Phase,
    /// Frames it has been Active: its picture is ready to show after a few (the first ones are blank).
    ready: u32,
    t: f32,
    /// Seconds the mouse has been off the screen.
    out: f32,
    mouse_uv: Option<(f64, f64)>,
    /// Computers: the terminal's own cursor (u, v: 0..1 left to right, top to bottom), moved by the mouse's motion.
    cursor: (f64, f64),
    /// Keypad button under the mouse, and one being shown pressed (index, seconds).
    hover: Option<usize>,
    flash: Option<(usize, f32)>,
    /// Desktop size in UI units and the scale it's drawn at (computers).
    desk: (i32, i32, i32),
    /// Live (Doom 3 style): the crosshair is the cursor, the view doesn't move.
    live: bool,
}

impl Session {
    /// The terminal's own picture is on its monitor (until then the standby one stays up).
    fn pictured(&self) -> bool {
        self.kind == Kind::Computer && self.phase == Phase::Active && self.ready > 3
    }
}

/// This terminal will come up on its own monitor: computers.rs shows nothing in the window while it waits for that
/// (it used to flash up there, on black, for a frame).
pub fn will_show(lvl: &dx_level::Level, actor: usize) -> bool {
    enabled() && mesh_actor_of(lvl, actor).is_some_and(|mi| crate::terminals::installed(lvl, mi).is_some())
}

static SESSION: Mutex<Option<Session>> = Mutex::new(None);
/// The computer UI's view for computers.rs while a terminal is diegetic.
static VIEW: Mutex<Option<CompView>> = Mutex::new(None);
static LEAVE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// The gamepad's cursor motion (logical pixels) while a terminal has its own cursor (keybinds.rs adds to it).
static PAD_DELTA: Mutex<Vec2> = Mutex::new(Vec2::ZERO);

/// A terminal is up with its own cursor: the pointer stays locked, the mouse's motion moves the cursor on the
/// monitor (keybinds.rs keeps the pad in its menu mode and hands its cursor motion here).
pub fn virtual_cursor() -> bool {
    SESSION.lock().ok().is_some_and(|s| s.as_ref().is_some_and(|s| s.kind == Kind::Computer && !s.live && s.phase != Phase::Closing))
}

pub fn add_pad_delta(d: Vec2) {
    if let Ok(mut p) = PAD_DELTA.lock() {
        *p += d;
    }
}

#[derive(Clone, Copy, Debug)]
pub struct CompView {
    /// Desktop size in UI units, and the whole-number scale drawn.
    pub sw: i32,
    pub sh: i32,
    pub s: i32,
    /// The mouse on the desktop (UI units), None while off the screen or not ready.
    pub mouse: Option<(i32, i32)>,
    /// The UI camera the computer's nodes render through.
    pub cam: Entity,
}

/// While a terminal is shown on its monitor: how computers.rs lays out and where its mouse is.
pub fn computer_view() -> Option<CompView> {
    VIEW.lock().ok().and_then(|v| *v)
}

/// The mouse left the screen for a second: the terminal closes (computers.rs).
pub fn take_leave() -> bool {
    LEAVE.swap(false, std::sync::atomic::Ordering::Relaxed)
}

/// A keypad is being used in the world: its window isn't drawn.
pub fn keypad_active() -> bool {
    SESSION.lock().ok().is_some_and(|s| s.as_ref().is_some_and(|s| s.kind == Kind::Keypad))
}

#[derive(Component)]
pub struct DgScreen;
#[derive(Component)]
pub struct DgCam;
#[derive(Component)]
pub struct DgKeyLcd;
#[derive(Component)]
pub struct DgKeyHover;

#[derive(Default)]
pub struct DgRes {
    screen: Option<(Entity, Handle<StandardMaterial>)>,
    cam: Option<(Entity, Handle<Image>, (i32, i32, i32))>,
    lcd: Option<(Entity, Handle<Image>, String)>,
    hover: Option<Entity>,
    gen: u64,
    /// Live mode: the level's terminals (actor, mesh actor), their screens as last worked out (by actor: rect and
    /// the shift it was made for), a terminal asked to come up (actor, seconds waited), and one just put down that
    /// doesn't come up again until the crosshair has left it.
    terminals: Vec<(usize, usize)>,
    rects: std::collections::HashMap<usize, (Rect3, DVec3)>,
    pending: Option<(usize, f32)>,
    block: Option<usize>,
}

/// A flat piece of a terminal's model in the world.
fn face_rect(lvl: &dx_level::Level, mi: usize, off: DVec3, f: &crate::terminals::Face) -> Rect3 {
    let ma = &lvl.mesh_actors[mi];
    let sc = draw_scale(&lvl.actors[ma.actor]);
    Rect3::new(to_world(ma, sc, f.bl) + off, to_world(ma, sc, f.br) + off, to_world(ma, sc, f.tl) + off)
}

/// A computer's screen in the world.
fn computer_rect(lvl: &dx_level::Level, mi: usize, off: DVec3) -> Option<Rect3> {
    use crate::terminals::Kind::*;
    let k = crate::terminals::installed(lvl, mi)?;
    matches!(k, Workstation | Kiosk | Security | Atm).then(|| face_rect(lvl, mi, off, &crate::terminals::model(k).screen))
}

fn quad_mesh(w: f32, h: f32) -> Mesh {
    use bevy::asset::RenderAssetUsages;
    use bevy::mesh::{Indices, PrimitiveTopology};
    let (x, y) = (w * 0.5, h * 0.5);
    let mut m = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
    m.insert_attribute(Mesh::ATTRIBUTE_POSITION, vec![[-x, -y, 0.0], [x, -y, 0.0], [x, y, 0.0], [-x, y, 0.0]]);
    m.insert_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 0.0, 1.0]; 4]);
    m.insert_attribute(Mesh::ATTRIBUTE_UV_0, vec![[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]]);
    m.insert_indices(Indices::U32(vec![0, 1, 2, 0, 2, 3]));
    m
}

/// A transform putting a quad (facing +Z, X right, Y up) on a rectangle, `lift` units out of it.
fn quad_tf(r: &Rect3, at: DVec3, lift: f64) -> Transform {
    let p = bevy(at + r.n * lift);
    let x = (bevy(r.c + r.right) - bevy(r.c)).normalize();
    let y = (bevy(r.c + r.up) - bevy(r.c)).normalize();
    let z = x.cross(y).normalize();
    Transform::from_translation(p).with_rotation(Quat::from_mat3(&Mat3::from_cols(x, y, z)))
}

fn mesh_actor_of(lvl: &dx_level::Level, actor: usize) -> Option<usize> {
    lvl.mesh_actors.iter().position(|m| m.actor == actor)
}

pub fn draw_scale(a: &dx_level::actors::ActorInfo) -> f64 {
    match unreal_pkg::props::find(&a.props, "DrawScale") {
        Some(unreal_pkg::props::Value::Float(f)) => *f as f64,
        _ => 1.0,
    }
}

/// How far the live picture stands off the model's own glass (it keeps the two from flickering).
const SCREEN_LIFT: f64 = 0.12;
const CAM_IN: f32 = 0.55;
const CAM_OUT: f32 = 0.45;
const ZOOM_FOV: f32 = 40.0;
/// How much of the view's height (and width) a computer's monitor fills while in use.
const FRAME_H: f64 = 0.62;
const FRAME_W: f64 = 0.8;

fn smooth(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// How far in the view is (0 = the eyes, 1 = at the screen).
fn blend(s: &Session) -> f32 {
    match s.phase {
        Phase::Opening => smooth(s.t / CAM_IN),
        Phase::Active => 1.0,
        Phase::Closing => 1.0 - smooth(s.t / CAM_OUT),
    }
}

/// Starts, runs and ends a session; computes the mouse on the screen; keeps the screen quad, the computers' UI
/// camera and the keypad display.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn diegetic_system(
    mut commands: Commands,
    time: Res<Time<Real>>,
    level: Res<LevelRes>,
    blockers: Res<crate::actors::Blockers>,
    window: Single<&Window>,
    cam: Single<(&Camera, &GlobalTransform), (With<FlyCam>, Without<SkyCam>)>,
    mut res: Local<DgRes>,
    (mut images, mut meshes, mut materials, mut hud, mut assets): (
        ResMut<Assets<Image>>,
        ResMut<Assets<Mesh>>,
        ResMut<Assets<StandardMaterial>>,
        ResMut<crate::classic_hud::ClassicHud>,
        ResMut<crate::weapons::RuntimeAssets>,
    ),
    binds: Res<crate::keybinds::Bindings>,
    motion: Res<bevy::input::mouse::AccumulatedMouseMotion>,
    mut tfs: Query<(&mut Transform, &mut Visibility), Or<(With<DgScreen>, With<DgKeyLcd>, With<DgKeyHover>)>>,
    decos: Query<&crate::actors::Deco>,
) {
    let _prof = crate::prof::scope("diegetic::diegetic_system");
    let lvl = &level.0;
    let dt = time.delta_secs().min(0.1);
    if crate::loader::new_map(&mut res.gen) {
        if let Ok(mut s) = SESSION.lock() {
            *s = None;
        }
        if let Ok(mut v) = VIEW.lock() {
            *v = None;
        }
        for e in [res.screen.take().map(|s| s.0), res.cam.take().map(|c| c.0), res.lcd.take().map(|l| l.0), res.hover.take()].into_iter().flatten() {
            commands.entity(e).try_despawn();
        }
        res.terminals.clear();
        res.rects.clear();
        res.pending = None;
        res.block = None;
    }
    // ---- live focus: a computer screen under the crosshair, close by, comes up by itself (Doom 3's GUIs).
    // (Before the session lock is taken: screen_open() asks live(), which takes it too.)
    let (camera, gt) = *cam;
    let eye = ue(gt.translation());
    let fwd = (ue(gt.translation() + *gt.forward()) - eye).normalize_or_zero();
    let no_session = SESSION.lock().map(|g| g.is_none()).unwrap_or(false);
    if live_mode() && no_session {
        if res.terminals.is_empty() {
            res.terminals = lvl
                .mesh_actors
                .iter()
                .enumerate()
                // (Security terminals are opened with Use and zoom in: their screen is small.)
                .filter(|(mi, _)| {
                    use crate::terminals::Kind::*;
                    matches!(crate::terminals::installed(lvl, *mi), Some(Workstation | Kiosk | Atm))
                })
                .map(|(mi, m)| (m.actor, mi))
                .collect();
        }
        let busy = crate::menus::open()
            || crate::inventory_screen::screen_open()
            || crate::consys::third_person()
            || crate::cinematic::active()
            || crate::ragdoll::dragging()
            || crate::carry::carrying()
            || crate::thirdperson::active();
        let mut under: Option<usize> = None;
        if !busy {
            let terms = res.terminals.clone();
            for (actor, mi) in terms {
                let at = lvl.mesh_actors[mi].location;
                let at = DVec3::new(at[0] as f64, at[1] as f64, at[2] as f64);
                if at.distance(eye) > LIVE_REACH + 120.0 {
                    continue;
                }
                let off = shift_of(&decos, mi);
                let rect = match res.rects.get(&actor) {
                    Some((r, o)) if o.distance(off) < 0.5 => *r,
                    _ => {
                        let Some(r) = computer_rect(lvl, mi, off) else { continue };
                        res.rects.insert(actor, (r, off));
                        r
                    }
                };
                // Facing it, close enough, the crosshair inside the picture.
                if fwd.dot(rect.n) > -0.1 {
                    continue;
                }
                if let Some((u, v)) = rect.hit(eye, fwd) {
                    let d = (rect.bl - eye).dot(rect.n) / fwd.dot(rect.n);
                    if (0.0..=1.0).contains(&u) && (0.0..=1.0).contains(&v) && d > 0.0 && d <= LIVE_REACH {
                        // (Not through a wall.)
                        let h = lvl.collision.trace(eye, eye + fwd * (d - 2.0).max(0.0), DVec3::ZERO);
                        if h.fraction >= 0.999 {
                            under = Some(actor);
                            break;
                        }
                    }
                }
            }
        }
        if res.block.is_some() && res.block != under {
            res.block = None;
        }
        match (under, res.pending) {
            (Some(a), None) if res.block != Some(a) && crate::computers::open_actor().is_none() => {
                crate::computers::frob(a);
                res.pending = Some((a, 0.0));
                if env_on!("DXVIEW_DGLOG") {
                    println!("DG live focus {}", lvl.actors[a].name);
                }
            }
            (_, Some((a, t))) => {
                // Waiting for it to open (computers.rs, next frame); it may refuse (an ATM out of order...).
                if crate::computers::open_actor() == Some(a) || t > 1.0 {
                    res.pending = None;
                    if t > 1.0 {
                        res.block = Some(a);
                    }
                } else {
                    res.pending = Some((a, t + dt));
                }
            }
            _ => {}
        }
    }
    let mut guard = SESSION.lock().unwrap_or_else(|e| e.into_inner());
    // ---- start
    if guard.is_none() && enabled() {
        let comp = crate::computers::open_actor();
        let keypad = crate::menus::keypad_blocker();
        if let Some(actor) = comp {
            let mi = mesh_actor_of(lvl, actor);
            let off = mi.map_or(DVec3::ZERO, |mi| shift_of(&decos, mi));
            if let Some((mi, rect)) = mi.and_then(|mi| Some((mi, computer_rect(lvl, mi, off)?))) {
                // The desktop: 640 x 480 stretched to the screen's shape; drawn at 2x for sharp text up close.
                let aspect = rect.w / rect.h.max(1e-3);
                let (sw, sh) = if aspect >= 4.0 / 3.0 { ((480.0 * aspect).round() as i32, 480) } else { (640, (640.0 / aspect).round() as i32) };
                *guard = Some(Session {
                    kind: Kind::Computer,
                    actor,
                    rect,
                    keys: None,
                    phase: Phase::Opening,
                    ready: 0,
                    t: 0.0,
                    out: 0.0,
                    mouse_uv: None,
                    cursor: (0.5, 0.45),
                    hover: None,
                    flash: None,
                    desk: (sw, sh, 2),
                    // Security terminals have a small screen: those still zoom in (Use opens them).
                    live: live_mode() && crate::terminals::installed(lvl, mi) != Some(crate::terminals::Kind::Security),
                });
            }
        } else if let Some(b) = keypad {
            if let Some(actor) = blockers.list.get(b).map(|c| c.actor) {
                let mi = mesh_actor_of(lvl, actor);
                let pad = mi.and_then(|mi| crate::terminals::installed(lvl, mi)).map(crate::terminals::model);
                if let (Some(mi), Some((m, (face, keys)))) = (mi, pad.and_then(|m| Some((m, m.pad.as_ref()?)))) {
                    let off = shift_of(&decos, mi);
                    let rect = face_rect(lvl, mi, off, face);
                    let lcd = face_rect(lvl, mi, off, &m.screen);
                    *guard = Some(Session {
                        kind: Kind::Keypad,
                        actor,
                        rect,
                        keys: Some((*keys, lcd)),
                        phase: Phase::Opening,
                        ready: 0,
                        t: 0.0,
                        out: 0.0,
                        mouse_uv: None,
                        cursor: (0.5, 0.5),
                        hover: None,
                        flash: None,
                        desk: (0, 0, 1),
                        live: live_mode(),
                    });
                }
            }
        }
    }
    // ---- run
    let mut view = None;
    let mut end = false;
    if let Some(s) = guard.as_mut() {
        s.t += dt;
        let ui_open = match s.kind {
            Kind::Computer => crate::computers::open_actor() == Some(s.actor),
            Kind::Keypad => crate::menus::keypad_blocker().is_some(),
        };
        if s.phase != Phase::Closing && !ui_open {
            s.phase = Phase::Closing;
            s.t = 0.0;
        }
        if s.phase == Phase::Opening && (s.live || s.t >= CAM_IN) {
            if env_on!("DXVIEW_DGLOG") {
                println!("DG active {:?} live {}", s.kind, s.live);
            }
            s.phase = Phase::Active;
            s.t = 0.0;
        }
        if s.phase == Phase::Closing && (s.live || s.t >= CAM_OUT) {
            end = true;
            if s.live {
                res.block = Some(s.actor);
            }
        }
        if s.phase == Phase::Active {
            s.ready = s.ready.saturating_add(1);
        }
        // The mouse on the screen.
        s.mouse_uv = None;
        let pad_d = PAD_DELTA.lock().map(|mut p| std::mem::take(&mut *p)).unwrap_or_default();
        if s.phase == Phase::Active && s.live {
            // Live: the crosshair is the cursor - where the view's centre meets the screen.
            let hit = s.rect.hit(eye, fwd).filter(|_| fwd.dot(s.rect.n) < -0.05);
            s.mouse_uv = hit.filter(|&(u, v)| {
                let inside = (-0.002..=1.002).contains(&u) && (-0.002..=1.002).contains(&v);
                let near = s.kind == Kind::Keypad && (-0.95..=1.15).contains(&u) && (-0.6..=1.15).contains(&v);
                inside || near
            });
            if let Some(uv) = env_val!("DXVIEW_DG_MOUSE").map(str::to_owned).and_then(|v| {
                let p: Vec<f64> = v.split(',').filter_map(|x| x.parse().ok()).collect();
                (p.len() == 2).then(|| (p[0], p[1]))
            }) {
                s.mouse_uv = Some(uv);
            }
            if let Some(uv) = s.mouse_uv {
                s.cursor = uv;
            }
            if env_on!("DXVIEW_DGLOG") && (s.t * 2.0).floor() != ((s.t - dt) * 2.0).floor() {
                println!("DG live mouse {:?} out {:.2}", s.mouse_uv, s.out);
            }
            // Looked away (or walked off): put down. A computer logs out; a keypad closes.
            let far = s.rect.c.distance(eye) > LIVE_FAR;
            s.out = if s.mouse_uv.is_some() && !far { 0.0 } else { s.out + dt };
            if s.out >= LIVE_LEAVE || far {
                s.out = 0.0;
                if env_on!("DXVIEW_DGLOG") {
                    println!("DG live leave {:?}{}", s.kind, if far { " (walked off)" } else { "" });
                }
                match s.kind {
                    Kind::Computer => LEAVE.store(true, std::sync::atomic::Ordering::Relaxed),
                    Kind::Keypad => crate::menus::close_keypad(),
                }
            }
        } else if s.phase == Phase::Active && s.kind == Kind::Computer {
            // The terminal's own cursor: the mouse's motion over the screen's size as seen now, so it moves like a
            // pointer would across the monitor, and never leaves it.
            let px = |u: f64, v: f64| camera.world_to_viewport(gt, bevy(s.rect.at(u, v))).ok();
            let (pw, ph) = match (px(0.0, 0.0), px(1.0, 0.0), px(0.0, 1.0)) {
                (Some(a), Some(b), Some(c)) => ((b - a).length().max(60.0), (c - a).length().max(45.0)),
                _ => (640.0, 480.0),
            };
            let sens = (crate::settings::mouse_sensitivity() / 3.0).clamp(0.4, 2.5);
            let d = motion.delta / window.scale_factor().max(0.1) * sens + pad_d;
            s.cursor.0 = (s.cursor.0 + d.x as f64 / pw as f64).clamp(0.0, 0.999);
            s.cursor.1 = (s.cursor.1 + d.y as f64 / ph as f64).clamp(0.0, 0.999);
            if let Some(uv) = env_val!("DXVIEW_DG_MOUSE").map(str::to_owned).and_then(|v| {
                let p: Vec<f64> = v.split(',').filter_map(|x| x.parse().ok()).collect();
                (p.len() == 2).then(|| (p[0], p[1]))
            }) {
                s.cursor = uv;
            }
            s.mouse_uv = Some(s.cursor);
        } else if s.phase == Phase::Active {
            if let Some(ray) = window.cursor_position().and_then(|c| camera.viewport_to_world(gt, c).ok()) {
                let o = ue(ray.origin);
                let d = (ue(ray.origin + *ray.direction) - o).normalize_or_zero();
                if let Some((u, v)) = s.rect.hit(o, d) {
                    let inside = (-0.002..=1.002).contains(&u) && (-0.002..=1.002).contains(&v);
                    // Keypads: the pad's whole face and its display above it count.
                    let near = s.kind == Kind::Keypad && (-0.95..=1.15).contains(&u) && (-0.6..=1.15).contains(&v);
                    if inside || near {
                        s.mouse_uv = Some((u, v));
                    }
                }
            }
            // Dev aid: DXVIEW_DG_MOUSE="u,v" holds the mouse there on the screen.
            if let Some(uv) = env_val!("DXVIEW_DG_MOUSE").map(str::to_owned).and_then(|v| {
                let p: Vec<f64> = v.split(',').filter_map(|x| x.parse().ok()).collect();
                (p.len() == 2).then(|| (p[0], p[1]))
            }) {
                s.mouse_uv = Some(uv);
            }
            // Dev aid: DXVIEW_DG_LEAVE=<secs> takes the mouse off the screen after that long.
            if env_val!("DXVIEW_DG_LEAVE").map(str::to_owned).and_then(|v| v.parse::<f32>().ok()).is_some_and(|t| s.t > t) {
                s.mouse_uv = None;
            }
            if s.mouse_uv.is_some() || (window.cursor_position().is_none() && !env_on!("DXVIEW_DG_LEAVE")) {
                s.out = 0.0;
            } else {
                s.out += dt;
                if s.out >= 1.0 {
                    s.out = 0.0;
                    if env_on!("DXVIEW_DGLOG") {
                        println!("DG leave {:?}", s.kind);
                    }
                    // A keypad stays up until Escape (pad B / Circle) or the code is entered; a computer's cursor
                    // can't leave its monitor (step away with Escape, right click or a walk key: computers.rs).
                    if s.kind == Kind::Computer && env_on!("DXVIEW_DG_LEAVE") {
                        LEAVE.store(true, std::sync::atomic::Ordering::Relaxed);
                    }
                }
            }
        }
        // Keypad buttons.
        s.hover = None;
        if let (Kind::Keypad, Some((k, _)), Some((u, v))) = (s.kind, s.keys, s.mouse_uv) {
            // The button under the point: within half its size of its centre (and a little over the gap).
            let near = |list: &[f64], at: f64, half: f64| list.iter().position(|c| (c - at).abs() <= half * 1.12);
            s.hover = near(&k.cols, u, k.size.0 / s.rect.w * 0.5).zip(near(&k.rows, v, k.size.1 / s.rect.h * 0.5)).map(|(c, r)| r * 3 + c);
            if binds.buttons.just_pressed(MouseButton::Left) {
                if let Some(i) = s.hover {
                    crate::menus::keypad_press_index(i);
                    s.flash = Some((i, 0.15));
                }
            }
        }
        // The number keys press the buttons too (HUDKeypadWindow.VirtualKeyPressed), on a live keypad as on the
        // classic one: the menu system doesn't read keys while the keypad is worked in the world.
        if s.kind == Kind::Keypad && s.live && s.phase == Phase::Active {
            const DIGITS: [(KeyCode, KeyCode, usize); 10] = [
                (KeyCode::Digit1, KeyCode::Numpad1, 0),
                (KeyCode::Digit2, KeyCode::Numpad2, 1),
                (KeyCode::Digit3, KeyCode::Numpad3, 2),
                (KeyCode::Digit4, KeyCode::Numpad4, 3),
                (KeyCode::Digit5, KeyCode::Numpad5, 4),
                (KeyCode::Digit6, KeyCode::Numpad6, 5),
                (KeyCode::Digit7, KeyCode::Numpad7, 6),
                (KeyCode::Digit8, KeyCode::Numpad8, 7),
                (KeyCode::Digit9, KeyCode::Numpad9, 8),
                (KeyCode::Digit0, KeyCode::Numpad0, 10),
            ];
            if binds.keys.just_pressed(KeyCode::Tab) {
                crate::menus::keypad_notes();
            }
            for (a, b, i) in DIGITS {
                if binds.keys.just_pressed(a) || binds.keys.just_pressed(b) {
                    crate::menus::keypad_press_index(i);
                    s.flash = Some((i, 0.15));
                }
            }
        }
        if let Some((_, t)) = s.flash.as_mut() {
            *t -= dt;
        }
        if s.flash.is_some_and(|f| f.1 <= 0.0) {
            s.flash = None;
        }
        ON_SCREEN.store(s.live && s.mouse_uv.is_some() && s.phase == Phase::Active, std::sync::atomic::Ordering::Relaxed);
        if s.kind == Kind::Computer && s.phase != Phase::Closing {
            let (sw, sh, sc) = s.desk;
            view = Some((sw, sh, sc, s.phase == Phase::Active, s.mouse_uv.map(|(u, v)| ((u * sw as f64).floor() as i32, (v * sh as f64).floor() as i32))));
        }
    }
    // ---- the computer UI camera and its image
    let want_cam = view.map(|v| (v.0, v.1, v.2));
    if res.cam.as_ref().map(|c| c.2) != want_cam {
        if let Some((e, img, _)) = res.cam.take() {
            commands.entity(e).try_despawn();
            images.remove(&img);
        }
        if let Some((sw, sh, sc)) = want_cam {
            let img = images.add(Image::new_target_texture((sw * sc) as u32, (sh * sc) as u32, TextureFormat::Bgra8UnormSrgb, None));
            let e = commands
                .spawn((
                    Camera2d,
                    Camera { order: -40, clear_color: ClearColorConfig::Custom(Color::BLACK), ..default() },
                    RenderTarget::Image(img.clone().into()),
                    DgCam,
                ))
                .id();
            res.cam = Some((e, img, (sw, sh, sc)));
        }
    }
    if let Ok(mut v) = VIEW.lock() {
        *v = match (view, res.cam.as_ref()) {
            (Some((sw, sh, s, ready, mouse)), Some((cam_e, _, _))) => Some(CompView { sw, sh, s, mouse: if ready { mouse } else { None }, cam: *cam_e }),
            _ => None,
        };
    }
    // ---- the screen quad (computers: the UI image; shown once the terminal has opened)
    let show_screen = guard.as_ref().is_some_and(|s| s.pictured());
    let cam_img = res.cam.as_ref().map(|c| c.1.clone());
    if let (Some(s), Some(img)) = (guard.as_ref(), cam_img.as_ref()) {
        if s.kind == Kind::Computer {
            let tf = quad_tf(&s.rect, s.rect.c, SCREEN_LIFT).with_scale(Vec3::new(s.rect.w as f32 / 52.5, s.rect.h as f32 / 52.5, 1.0));
            match res.screen.as_ref() {
                Some((e, mat)) => {
                    if let Some(mut m) = materials.get_mut(mat) {
                        if m.base_color_texture.as_ref() != Some(img) {
                            m.base_color_texture = Some(img.clone());
                        }
                    }
                    if let Ok((mut t, mut v)) = tfs.get_mut(*e) {
                        if *t != tf {
                            *t = tf;
                        }
                        v.set_if_neq(if show_screen { Visibility::Visible } else { Visibility::Hidden });
                    }
                }
                None => {
                    let mat = materials.add(StandardMaterial {
                        base_color_texture: Some(img.clone()),
                        unlit: true,
                        cull_mode: None,
                        double_sided: true,
                        ..default()
                    });
                    let e = commands
                        .spawn((
                            Mesh3d(meshes.add(quad_mesh(1.0, 1.0))),
                            MeshMaterial3d(mat.clone()),
                            tf,
                            Visibility::Hidden,
                            DgScreen,
                            bevy::light::NotShadowCaster,
                            bevy::light::NotShadowReceiver,
                        ))
                        .id();
                    res.screen = Some((e, mat));
                }
            }
        }
    } else if let Some((e, _)) = res.screen.as_ref() {
        if let Ok((_, mut v)) = tfs.get_mut(*e) {
            v.set_if_neq(Visibility::Hidden);
        }
    }
    // ---- keypads: the display above the pad and the button under the mouse
    let kp = guard.as_ref().filter(|s| s.kind == Kind::Keypad && s.phase != Phase::Closing).map(|s| (s.rect, s.hover, s.flash, s.keys));
    if let Some((rect, hover, flash, Some((keys, lcd)))) = kp {
        let (input, result, len) = crate::menus::keypad_state().unwrap_or_default();
        let label = match result {
            Some(true) => "GRANTED".to_string(),
            Some(false) => "DENIED".to_string(),
            // The digits typed, then a dash for each one still to come.
            None => input.chars().map(|c| c.to_string()).chain(std::iter::repeat_n("-".to_string(), len.saturating_sub(input.chars().count()))).collect::<Vec<_>>().join(" "),
        };
        let key = format!("{label}|{result:?}");
        let tf = quad_tf(&lcd, lcd.c, 0.08).with_scale(Vec3::new(lcd.w as f32 / 52.5, lcd.h as f32 / 52.5, 1.0));
        if res.lcd.as_ref().map(|l| l.2.as_str()) != Some(key.as_str()) {
            let img = lcd_image(&mut hud, &mut assets, &label, result, lcd.w / lcd.h);
            match res.lcd.as_mut() {
                Some((e, h, k)) => {
                    if let Some(mut im) = images.get_mut(h) {
                        *im = img;
                    }
                    *k = key;
                    let _ = e;
                }
                None => {
                    let h = images.add(img);
                    let mat = materials.add(StandardMaterial { base_color_texture: Some(h.clone()), unlit: true, cull_mode: None, ..default() });
                    let e = commands
                        .spawn((Mesh3d(meshes.add(quad_mesh(1.0, 1.0))), MeshMaterial3d(mat), Transform::default(), Visibility::Hidden, DgKeyLcd, bevy::light::NotShadowCaster))
                        .id();
                    res.lcd = Some((e, h, key));
                }
            }
        }
        if let Some((e, _, _)) = res.lcd.as_ref() {
            if let Ok((mut t, mut v)) = tfs.get_mut(*e) {
                *t = tf;
                v.set_if_neq(Visibility::Visible);
            }
        }
        // The hovered (or just pressed) button lit.
        let shown = flash.map(|f| f.0).or(hover);
        if res.hover.is_none() {
            let mat = materials.add(StandardMaterial {
                base_color: Color::srgba(0.6, 0.9, 1.0, 0.35),
                unlit: true,
                alpha_mode: AlphaMode::Add,
                cull_mode: None,
                ..default()
            });
            let e = commands.spawn((Mesh3d(meshes.add(quad_mesh(1.0, 1.0))), MeshMaterial3d(mat), Transform::default(), Visibility::Hidden, DgKeyHover, bevy::light::NotShadowCaster)).id();
            res.hover = Some(e);
        }
        if let Some(Ok((mut t, mut v))) = res.hover.map(|e| tfs.get_mut(e)) {
            match shown {
                Some(i) => {
                    // (A pressed key glows brighter than one only pointed at: the quad over it grows to its rim.)
                    let grow = if flash.is_some() { 1.0 } else { 0.9 };
                    *t = quad_tf(&rect, rect.at(keys.cols[i % 3], 1.0 - keys.rows[i / 3]), 0.04)
                        .with_scale(Vec3::new((keys.size.0 * grow) as f32 / 52.5, (keys.size.1 * grow) as f32 / 52.5, 1.0));
                    v.set_if_neq(Visibility::Visible);
                }
                None => {
                    v.set_if_neq(Visibility::Hidden);
                }
            }
        }
    } else {
        for e in [res.lcd.as_ref().map(|l| l.0), res.hover].into_iter().flatten() {
            if let Ok((_, mut v)) = tfs.get_mut(e) {
                v.set_if_neq(Visibility::Hidden);
            }
        }
    }
    if end {
        *guard = None;
    }
    if guard.is_none() {
        ON_SCREEN.store(false, std::sync::atomic::Ordering::Relaxed);
    }
}

/// The keypad's display: the code typed (or the result) in green on black.
fn lcd_image(hud: &mut crate::classic_hud::ClassicHud, assets: &mut crate::weapons::RuntimeAssets, text: &str, result: Option<bool>, aspect: f64) -> Image {
    use crate::uicanvas::{Canvas, HAlign, Style, VAlign};
    // The display's own shape; the lettering drawn at twice the size (4x under the HD interface's text).
    let h = 24;
    let w = ((h as f64 * aspect).round() as i32).clamp(40, 120);
    let mut c = Canvas::new(w, h, 4);
    c.fill(0, 0, w, h, Style::Normal, [5, 18, 9]);
    c.fill(0, 0, w, 1, Style::Normal, [2, 8, 4]);
    let col = match result {
        Some(true) => [96, 255, 120],
        Some(false) => [255, 80, 64],
        None => [110, 240, 130],
    };
    if let Some(font) = hud.font(assets, if w < 64 { "FontMenuSmall" } else { "FontMenuHeaders" }) {
        c.text(&font, 0, 0, w, h, HAlign::Center, VAlign::Center, col, text);
    }
    let mut img = Image::new(
        bevy::render::render_resource::Extent3d { width: (w * c.s) as u32, height: (h * c.s) as u32, depth_or_array_layers: 1 },
        bevy::render::render_resource::TextureDimension::D2,
        c.to_rgba8(),
        TextureFormat::Rgba8UnormSrgb,
        bevy::asset::RenderAssetUsages::default(),
    );
    img.sampler = bevy::image::ImageSampler::linear();
    img
}

/// The view's place for drawing (PostUpdate, before transforms propagate): eased from the eyes to in front of the
/// screen; the eyes come back in First (game logic always sees them).
static EYE: Mutex<Option<(Transform, f32, Visibility)>> = Mutex::new(None);

pub fn place_system(
    window: Single<&Window>,
    mut cam: Single<(&mut Transform, &mut Projection), (With<FlyCam>, Without<SkyCam>)>,
    mut vm: Single<&mut Visibility, With<crate::weapons::ViewModelRoot>>,
) {
    let guard = SESSION.lock().unwrap_or_else(|e| e.into_inner());
    let Some(s) = guard.as_ref() else { return };
    let k = blend(s);
    let (tf, proj) = &mut *cam;
    let Projection::Perspective(pp) = &mut **proj else { return };
    let eye_tf = **tf;
    let eye_fov = pp.fov;
    if let Ok(mut e) = EYE.lock() {
        *e = Some((eye_tf, eye_fov, **vm));
    }
    // Live: the view stays the player's; the weapon is lowered while the terminal is up (Doom 3's Weapon_GUI).
    if s.live {
        if s.phase != Phase::Closing {
            vm.set_if_neq(Visibility::Hidden);
        }
        return;
    }
    // Fit the screen. Computers keep the player's own field of view with the monitor filling about 60% of the
    // view's height, the room still round it (as a terminal in Prey / Human Revolution); keypads (with room for
    // the display above) at the zoom field of view.
    let fov = match s.kind {
        Kind::Computer => eye_fov,
        Kind::Keypad => ZOOM_FOV.to_radians(),
    };
    let aspect = (window.width() / window.height().max(1.0)) as f64;
    let r = &s.rect;
    let (h_fit, c) = match s.kind {
        Kind::Computer => ((r.h / FRAME_H).max(r.w / (aspect * FRAME_W)), r.c),
        Kind::Keypad => {
            // The buttons and the display together.
            let c = s.keys.map_or(r.c, |(_, l)| (r.c + l.c) * 0.5);
            ((r.h * 1.5).max(r.w * 2.0 / aspect) * 1.35, c)
        }
    };
    let dist = (h_fit * 0.5) / (fov as f64 * 0.5).tan();
    let pos = bevy(c + r.n * dist);
    let up = (bevy(c + r.up) - bevy(c)).normalize();
    let target = Transform::from_translation(pos).looking_at(bevy(c), up);
    if env_on!("DXVIEW_DGLOG") {
        println!("DG {:?} {:?} rect c={:?} n={:?} up={:?} right={:?} w={:.1} h={:.1} dist={dist:.1} k={k:.2} eye={:?}", s.kind, s.phase, r.c, r.n, r.up, r.right, r.w, r.h, eye_tf.translation);
    }
    tf.translation = eye_tf.translation.lerp(target.translation, k);
    tf.rotation = eye_tf.rotation.slerp(target.rotation, k);
    pp.fov = eye_fov + (fov - eye_fov) * k;
    if k > 0.02 {
        vm.set_if_neq(Visibility::Hidden);
    }
}

pub fn restore_system(
    mut cam: Single<(&mut Transform, &mut Projection), (With<FlyCam>, Without<SkyCam>)>,
    mut vm: Single<&mut Visibility, With<crate::weapons::ViewModelRoot>>,
) {
    if let Some((t, fov, v)) = EYE.lock().ok().and_then(|mut e| e.take()) {
        let (tf, proj) = &mut *cam;
        **tf = t;
        if let Projection::Perspective(pp) = &mut **proj {
            pp.fov = fov;
        }
        **vm = v;
    }
}

/// An idle terminal's standby screen in the world (desktop.rs).
#[derive(Component)]
pub struct DgStandby;

struct StandbyScreen {
    e: Entity,
    img: Handle<Image>,
    base: Vec<[f32; 4]>,
    size: (i32, i32),
    tick: i64,
}

#[derive(Default)]
pub struct StandbyRes {
    gen: u64,
    /// Terminals with a screen: actor, class, where the screen is, node name, logo texture.
    list: Option<Vec<(usize, String, Rect3, String, String)>>,
    shown: std::collections::HashMap<usize, StandbyScreen>,
    /// When this map came in.
    t0: f32,
}

/// How near (Unreal units) an idle terminal shows its standby screen, and how many at once.
const STANDBY_NEAR: f64 = 1100.0;
const STANDBY_MAX: usize = 6;

/// Idle terminals near the player run: a standby screen (the node's logo, a login box with a blinking caret, the
/// clock) on the monitor, redrawn as the caret blinks. Not the one in use (its live desktop is there).
#[allow(clippy::too_many_arguments)]
pub fn standby_system(
    mut commands: Commands,
    vtime: Res<Time>,
    level: Res<LevelRes>,
    cam: Single<&GlobalTransform, (With<FlyCam>, Without<SkyCam>)>,
    (mut images, mut meshes, mut materials, mut hud, mut assets): (
        ResMut<Assets<Image>>,
        ResMut<Assets<Mesh>>,
        ResMut<Assets<StandardMaterial>>,
        ResMut<crate::classic_hud::ClassicHud>,
        ResMut<crate::weapons::RuntimeAssets>,
    ),
    mut res: Local<StandbyRes>,
    decos: Query<&crate::actors::Deco>,
) {
    let _prof = crate::prof::scope("diegetic::standby_system");
    let lvl = &level.0;
    let new_map = crate::loader::new_map(&mut res.gen);
    if new_map {
        res.t0 = vtime.elapsed_secs();
    }
    if new_map || !enabled() {
        for (_, sc) in res.shown.drain() {
            commands.entity(sc.e).try_despawn();
            images.remove(&sc.img);
        }
        if new_map {
            res.list = None;
        }
        if !enabled() {
            return;
        }
    }
    // (Measured once the map's terminals have settled onto their desks.)
    if res.list.is_none() && vtime.elapsed_secs() - res.t0 < 2.0 {
        return;
    }
    if res.list.is_none() {
        let mut list = Vec::new();
        for (i, a) in lvl.actors.iter().enumerate() {
            let Some(base) = screen_class(a) else { continue };
            let Some(mi) = mesh_actor_of(lvl, i) else { continue };
            let Some(rect) = computer_rect(lvl, mi, shift_of(&decos, mi)) else { continue };
            let (name, logo) = crate::computers::node_name_logo(lvl, i, &mut assets);
            list.push((i, base.to_string(), rect, name, logo));
        }
        res.list = Some(list);
    }
    let eye = ue(cam.translation());
    let fwd = ue(cam.translation() + *cam.forward()) - eye;
    let busy = SESSION.lock().ok().and_then(|s| s.as_ref().filter(|s| s.pictured()).map(|s| s.actor));
    let mut want: Vec<(f64, usize)> = Vec::new();
    for (k, (actor, _, rect, _, _)) in res.list.as_ref().unwrap().iter().enumerate() {
        if Some(*actor) == busy || crate::scriptworld::is_hidden(*actor) {
            continue;
        }
        let to = rect.c - eye;
        let d = to.length();
        if d > STANDBY_NEAR || rect.n.dot(-to) <= 0.0 || (d > 150.0 && to.dot(fwd) < -0.2 * d) {
            continue;
        }
        want.push((d, k));
    }
    want.sort_by(|a, b| a.0.total_cmp(&b.0));
    want.truncate(STANDBY_MAX);
    let keep: Vec<usize> = want.iter().map(|w| res.list.as_ref().unwrap()[w.1].0).collect();
    let gone: Vec<usize> = res.shown.keys().copied().filter(|a| !keep.contains(a)).collect();
    for a in gone {
        if let Some(sc) = res.shown.remove(&a) {
            commands.entity(sc.e).try_despawn();
            images.remove(&sc.img);
        }
    }
    if want.is_empty() {
        return;
    }
    let secs = vtime.elapsed_secs_f64();
    let tick = (secs * 2.0).floor() as i64;
    // Twice as fine with the HD interface; then one screen is redrawn a frame, so they don't all land on one.
    let sharp = if crate::uicanvas::hd_on() { 2 } else { 1 };
    let mut drawn = false;
    let fonts = (hud.font(&mut assets, "FontMenuSmall"), hud.font(&mut assets, "FontMenuHeaders"), hud.font(&mut assets, "FontMenuTitle"));
    let (Some(small), Some(headers), Some(title)) = fonts else { return };
    for (_, k) in want {
        let (actor, class, rect, name, logo_name) = res.list.as_ref().unwrap()[k].clone();
        let logo = if logo_name.is_empty() { None } else { hud.tex(&mut assets, &logo_name) };
        let draw = |base: &[[f32; 4]], size: (i32, i32)| {
            let mut c = crate::uicanvas::Canvas::new(size.0, size.1, sharp);
            c.px.copy_from_slice(base);
            crate::desktop::standby_over(&mut c, &class, &small, &headers, &title, logo.as_ref(), &name, secs);
            let mut img = Image::new(
                bevy::render::render_resource::Extent3d { width: (size.0 * sharp) as u32, height: (size.1 * sharp) as u32, depth_or_array_layers: 1 },
                bevy::render::render_resource::TextureDimension::D2,
                c.to_rgba8(),
                TextureFormat::Rgba8UnormSrgb,
                bevy::asset::RenderAssetUsages::default(),
            );
            img.sampler = bevy::image::ImageSampler::linear();
            img
        };
        match res.shown.get_mut(&actor) {
            Some(sc) => {
                // (HD switched meanwhile: its wallpaper is the wrong size.)
                if sc.base.len() != (size_of_base(sc.size, sharp)) {
                    sc.base = crate::desktop::standby_base(sc.size.0, sc.size.1, sharp, &name).px;
                }
                if sc.tick != tick && !drawn {
                    drawn = true;
                    sc.tick = tick;
                    let img = draw(&sc.base, sc.size);
                    if let Some(mut im) = images.get_mut(&sc.img) {
                        *im = img;
                    }
                }
            }
            None => {
                let size = crate::desktop::standby_size(rect.w / rect.h.max(1e-3));
                let base = crate::desktop::standby_base(size.0, size.1, sharp, &name).px;
                let h = images.add(draw(&base, size));
                let mat = materials.add(StandardMaterial { base_color_texture: Some(h.clone()), unlit: true, cull_mode: None, double_sided: true, ..default() });
                let tf = quad_tf(&rect, rect.c, SCREEN_LIFT * 0.5).with_scale(Vec3::new(rect.w as f32 / 52.5, rect.h as f32 / 52.5, 1.0));
                let e = commands
                    .spawn((Mesh3d(meshes.add(quad_mesh(1.0, 1.0))), MeshMaterial3d(mat), tf, Visibility::Visible, DgStandby, bevy::light::NotShadowCaster, bevy::light::NotShadowReceiver))
                    .id();
                if env_on!("DXVIEW_DGLOG") {
                    println!("DG standby {} {class} at {:?} n {:?} {:.1} x {:.1} tf {:?}", lvl.actors[actor].name, rect.c, rect.n, rect.w, rect.h, tf);
                }
                res.shown.insert(actor, StandbyScreen { e, img: h, base, size, tick });
            }
        }
    }
}

fn size_of_base(size: (i32, i32), s: i32) -> usize {
    (size.0 * s * size.1 * s) as usize
}

pub fn reset_level() {
    if let Ok(mut s) = SESSION.lock() {
        *s = None;
    }
    if let Ok(mut v) = VIEW.lock() {
        *v = None;
    }
    LEAVE.store(false, std::sync::atomic::Ordering::Relaxed);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terminals::{model, Kind::*};
    #[test]
    fn screen_ray_hits_its_middle() {
        let f = &model(Kiosk).screen;
        let r = Rect3::new(DVec3::from(f.bl), DVec3::from(f.br), DVec3::from(f.tl));
        // The public terminal faces +X.
        assert!(r.n.x > 0.9, "{:?}", r.n);
        let (u, v) = r.hit(r.c + r.n * 50.0, -r.n).unwrap();
        assert!((u - 0.5).abs() < 1e-6 && (v - 0.5).abs() < 1e-6);
        // Left on screen is +Y (the viewer looks along -X).
        let (u, _) = r.hit(r.c + r.n * 50.0 + DVec3::Y * 5.0, -r.n).unwrap();
        assert!(u < 0.5);
    }
    #[test]
    fn keypads_have_twelve_buttons_apart() {
        for k in [Keypad1, Keypad2, Keypad3] {
            let (f, keys) = model(k).pad.as_ref().unwrap();
            let r = Rect3::new(DVec3::from(f.bl), DVec3::from(f.br), DVec3::from(f.tl));
            assert!((keys.cols[1] - keys.cols[0]) * r.w > keys.size.0, "{k:?}");
            assert!((keys.rows[1] - keys.rows[0]) * r.h > keys.size.1, "{k:?}");
        }
    }
}
