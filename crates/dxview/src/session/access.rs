//! Accessibility (Settings > Accessibility). All off by default; the Classic / Modern switch leaves them alone, since
//! they're about the player and not the look:
//! - **Subtitle Size**: conversation, bark and infolink text 1.5x or 2x as big.
//! - **Subtitle Backing**: a dark box behind barks, infolinks and first-person conversations.
//! - **Sound Captions**: what can be heard in the world, written with the side it comes from.
//! - **Colour-Blind Mode**: the red / green of the crosshair, health and meters becomes orange / blue, and the picture's
//!   colours are shifted so what a red-, green- or blue-blind eye would lose shows (daltonization, shaders/gamma.wesl).
//! - **Screen Flashes** and **Camera Shake**: full, reduced or off.
//! - **Controller Aim Assist**: the stick slows on an enemy; at the higher step it's also drawn gently toward him.
//! - **Reading Size**: datacubes, books, the message log and object labels 1.5x or 2x as big (as far as they fit).
//! - **Reading Time** / **Conversations Wait For You**: lines stay up longer, or until you go on.
//! - **Crosshair Size / Color**, **People / Item Markers** (ui/sightmarks.rs).
//! - **Mono Sound**: both ears get everything.
//! - **Screen Distortion**: the swaying, narrowing view when drunk, drugged or poisoned.
//! - **Lean / Walk / Aim / Fire toggles** ([`Latches`], in keybinds.rs), **Swap Sticks** and **One-Handed Layouts**
//!   (input/onehand.rs).
//! - **Game Speed**, **Damage Taken**, **Hacking Time**: single player only.

use bevy::input::ButtonInput;
use bevy::math::{DVec3, Vec2};
use bevy::prelude::{KeyCode, MouseButton, Res};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

/// 1.0, 1.5 or 2.0.
pub fn subtitle_scale() -> f32 {
    [1.0, 1.5, 2.0][(setting!("SubtitleSize") as usize).min(2)]
}

/// A font's name at the subtitle size (ClassicHud::font reads "Name@150").
pub fn subtitle_font(name: &'static str) -> &'static str {
    let k = subtitle_scale();
    if k <= 1.0 {
        return name;
    }
    crate::util::intern(&format!("{name}@{}", (k * 100.0) as i32))
}

/// How dark the box behind subtitles is (0 = as the original).
pub fn subtitle_backing() -> f32 {
    [0.0, 0.55, 0.9][(setting!("SubtitleBacking") as usize).min(2)]
}

/// How much bigger text to read on the HUD is.
pub fn reading_scale() -> f32 {
    [1.0, 1.5, 2.0][(setting!("ReadingSize") as usize).min(2)]
}

/// A font `k` times as big (ClassicHud::font reads "Name@150").
pub fn sized_font(name: &'static str, k: f32) -> &'static str {
    if k <= 1.0 {
        return name;
    }
    crate::util::intern(&format!("{name}@{}", (k * 100.0) as i32))
}

pub fn reading_font(name: &'static str) -> &'static str {
    sized_font(name, reading_scale())
}

/// How much longer a line of `chars` letters stays up than it would (seconds).
pub fn extra_time(chars: usize) -> f32 {
    [0.0, 1.0, 2.0][(setting!("ReadTime") as usize).min(2)] * (chars as f32 * 0.035).clamp(1.0, 6.0)
}

/// Third-person conversations hold each finished line until the player goes on.
pub fn conversation_waits() -> bool {
    setting!("ConversationWait") > 0.5
}

pub fn crosshair_scale() -> f32 {
    [1.0, 1.5, 2.0, 3.0][(setting!("CrosshairSize") as usize).min(3)]
}

/// The crosshair's colour with nobody under it.
pub fn crosshair_color() -> [f32; 3] {
    [[1.0, 1.0, 1.0], [1.0, 0.95, 0.1], [0.1, 1.0, 1.0], [1.0, 0.25, 1.0], [0.2, 1.0, 0.2]][(setting!("CrosshairColor") as usize).min(4)]
}

/// Strength of the drunk / drugged view (sway, narrowing, the picture over the screen).
pub fn distortion() -> f32 {
    [1.0, 0.35, 0.0][(setting!("ScreenDistortion") as usize).min(2)]
}

/// Helps that change the game's rules are for single player.
fn alone() -> bool {
    !crate::netplay::active()
}

/// The world's speed. Conversations, cut scenes and the title run at full speed: their voices do.
pub fn game_speed() -> f32 {
    let k = [1.0, 0.9, 0.8, 0.7, 0.6, 0.5][(setting!("GameSpeed") as usize).min(5)];
    if k >= 1.0 || !alone() || crate::cinematic::active() || crate::consys::third_person() || crate::menus::intro_map() {
        1.0
    } else {
        k
    }
}

/// The share of any harm that reaches the player.
pub fn damage_taken() -> f32 {
    if alone() { [1.0, 0.75, 0.5, 0.25, 0.0][(setting!("DamageTaken") as usize).min(4)] } else { 1.0 }
}

/// How fast the trace on a hacked computer runs (0 = never catches up).
pub fn hack_pace() -> f32 {
    if alone() { [1.0, 0.5, 0.25, 0.0][(setting!("HackTime") as usize).min(3)] } else { 1.0 }
}

/// 0 off, 1 protanopia, 2 deuteranopia, 3 tritanopia.
pub fn color_blind() -> u32 {
    (setting!("ColorBlind") as u32).min(3)
}

/// Screen flashes' strength.
pub fn flash() -> f32 {
    [1.0, 0.35, 0.0][(setting!("ScreenFlashes") as usize).min(2)]
}

/// Camera shake's strength.
pub fn shake() -> f32 {
    [1.0, 0.4, 0.0][(setting!("CameraShake") as usize).min(2)]
}

/// The crosshair's colours: hostile, friendly.
pub fn hostile() -> [f32; 3] {
    if color_blind() > 0 { [1.0, 0.45, 0.0] } else { [1.0, 0.0, 0.0] }
}
pub fn friendly() -> [f32; 3] {
    if color_blind() > 0 { [0.3, 0.65, 1.0] } else { [0.0, 1.0, 0.0] }
}

/// Settings that live outside this module's callers, once a frame (First).
pub fn access_system(mut b: bevy::prelude::Query<&mut crate::dynlight::Brightness>, weapons: Option<Res<crate::weapons::Weapons>>) {
    crate::uicanvas::set_blind_palette(color_blind() > 0);
    imsim_audio::set_mono(setting!("MonoSound") > 0.5);
    let gun = weapons.as_ref().is_some_and(|w| w.held.as_ref().is_some_and(|h| !h.stats.item && !h.stats.hand_to_hand));
    GUN_IN_HAND.store(gun, Ordering::Relaxed);
    let sights = weapons.is_some_and(|w| w.held.as_ref().is_some_and(|h| crate::aimmode::on() && !h.stats.has_scope && crate::aimmode::sightable(h)));
    SIGHTS_IN_HAND.store(sights, Ordering::Relaxed);
    let mode = color_blind() as f32;
    for mut b in &mut b {
        if b.pad0 != mode {
            b.pad0 = mode;
        }
    }
}

// -------------------------------------------------------------------------------------- press instead of hold

static GUN_IN_HAND: AtomicBool = AtomicBool::new(false);
/// It has sights to aim down and no scope (a scope's key is a switch as it is).
static SIGHTS_IN_HAND: AtomicBool = AtomicBool::new(false);

/// An input that stays held from one press to the next.
#[derive(Default, Clone, Copy)]
struct Latch {
    on: bool,
    was: bool,
}

impl Latch {
    /// Turns this frame's state of input `k` into the latched one.
    fn step<T: Copy + Eq + std::hash::Hash + Send + Sync + 'static>(&mut self, inp: &mut ButtonInput<T>, k: T, enabled: bool) {
        if !enabled {
            // (The key is the player's own again, down or not.)
            *self = Latch::default();
            return;
        }
        if inp.just_pressed(k) {
            self.on = !self.on;
        }
        inp.reset(k);
        if self.on || self.was {
            inp.press(k);
            if self.was {
                inp.clear_just_pressed(k);
            }
            if !self.on {
                inp.release(k);
            }
        }
        self.was = self.on;
    }
}

/// The Toggle Lean, Walk / Run and Fire options, on the game's own inputs once they're put together (keybinds.rs).
#[derive(Default)]
pub struct Latches {
    left: Latch,
    right: Latch,
    walk: Latch,
    fire: Latch,
    aim: Latch,
}

impl Latches {
    pub fn step(&mut self, keys: &mut ButtonInput<KeyCode>, buttons: &mut ButtonInput<MouseButton>, play: bool) {
        let lean = play && (setting!("ToggleLean") > 0.5 || crate::onehand::on());
        // Leaning ends when you walk off, or lean the other way.
        if [KeyCode::KeyW, KeyCode::KeyA, KeyCode::KeyS, KeyCode::KeyD].iter().any(|k| keys.pressed(*k)) {
            self.left.on = false;
            self.right.on = false;
        }
        if keys.just_pressed(KeyCode::KeyQ) {
            self.right.on = false;
        }
        if keys.just_pressed(KeyCode::KeyE) {
            self.left.on = false;
        }
        self.left.step(keys, KeyCode::KeyQ, lean);
        self.right.step(keys, KeyCode::KeyE, lean);
        self.walk.step(keys, KeyCode::ShiftLeft, play && setting!("ToggleWalk") > 0.5);
        let aim = setting!("ToggleAim") > 0.5 || crate::onehand::on();
        self.aim.step(keys, KeyCode::KeyZ, play && aim && SIGHTS_IN_HAND.load(Ordering::Relaxed));
        // Fire: guns only (a blow, a tool or a medkit is one press as it is).
        self.fire.step(buttons, MouseButton::Left, play && GUN_IN_HAND.load(Ordering::Relaxed) && setting!("ToggleFire") > 0.5);
    }
}

// ------------------------------------------------------------------------------------------------ aim assist

/// Where the nearest visible enemy is from the crosshair (yaw right, pitch up; radians), for the pull.
static TARGET: Mutex<Option<Vec2>> = Mutex::new(None);

pub fn set_target(t: Option<Vec2>) {
    if let Ok(mut g) = TARGET.lock() {
        *g = t;
    }
}

/// The cone the pull works in.
pub const PULL_CONE: f32 = 0.10;

pub fn pull_on() -> bool {
    // (Not against other players: there it's an unfair edge.)
    setting!("PadAimSlowdown") > 1.5 && !crate::deathmatch::versus()
}

/// The pull for this frame, added to the stick's own turn: only while the player is steering or walking, gentle, and
/// weaker the nearer the crosshair already is.
pub fn pull(dt: f32, steering: bool) -> Vec2 {
    if !steering || !pull_on() {
        return Vec2::ZERO;
    }
    let Some(t) = TARGET.lock().ok().and_then(|g| *g) else { return Vec2::ZERO };
    let far = t.length();
    if !(0.002..PULL_CONE).contains(&far) {
        return Vec2::ZERO;
    }
    let rate = 0.45 * (1.0 - far / PULL_CONE).max(0.2);
    (t / far * rate * dt).clamp_length_max(far)
}

// -------------------------------------------------------------------------------------------- sound captions

struct Line {
    text: &'static str,
    from: DVec3,
    left: f32,
}

static LINES: Mutex<Vec<Line>> = Mutex::new(Vec::new());
const LAST: f32 = 2.5;
const MOST: usize = 5;

/// What a sound is, in words (None: not worth a line).
fn words(sound: &str) -> Option<&'static str> {
    let s = sound.rsplit('.').next().unwrap_or(sound).to_ascii_lowercase();
    let has = |w: &[&str]| w.iter().any(|w| s.contains(w));
    Some(if has(&["explosion"]) {
        "Explosion"
    } else if has(&["klaxon", "alarm", "siren"]) {
        "Alarm"
    } else if has(&["silenc", "stealthpistolfire"]) {
        "Muffled shot"
    } else if has(&["gepgunfire", "rocketignite", "lawfire", "rocket"]) {
        "Rocket"
    } else if has(&["flamethrower"]) {
        "Flamethrower"
    } else if has(&["prodfire", "empzap"]) {
        "Electric crackle"
    } else if has(&["batonfire", "crowbarfire", "knifefire", "swordfire"]) {
        "Swing"
    } else if s.ends_with("fire") || has(&["gunfire", "riflefire", "pistolfire", "shotgunfire", "fire20mm"]) {
        "Gunfire"
    } else if has(&["glassbreak"]) {
        "Glass breaking"
    } else if has(&["ricochet", "bulletproofhit"]) {
        "Bullet impact"
    } else if has(&["death", "unconscious"]) {
        "Death cry"
    } else if has(&["pain"]) {
        "Cry of pain"
    } else if has(&["gasp", "cough"]) {
        "Choking"
    } else if has(&["bodythud"]) {
        "Something heavy falls"
    } else if has(&["dog"]) {
        "Dog barking"
    } else if has(&["karkian"]) {
        "Karkian growl"
    } else if has(&["greasel"]) {
        "Greasel hiss"
    } else if has(&["grayalert", "grayattack", "grayidle", "grayflee"]) {
        "Gray screech"
    } else if has(&["ratsqueak"]) {
        "Rat"
    } else if has(&["turretlocked", "autoturretmove", "turretswitch"]) {
        "Turret"
    } else if has(&["robot", "botwalk", "botservo"]) {
        "Robot"
    } else if s.starts_with("beep") {
        "Beeping"
    } else if has(&["splash"]) {
        "Splash"
    } else if has(&["door", "gate", "hatch"]) {
        "Door"
    } else if has(&["spark", "electricity"]) {
        "Sparks"
    } else if has(&["steps", "footstep", "walk", "boot", "step1", "step2", "step3", "step4"]) {
        "Footsteps"
    } else if has(&["phone"]) {
        "Phone ringing"
    } else {
        return None;
    })
}

/// A sound started in the world (sound.rs), `gain` as loud as it is here.
pub fn heard(sound: &str, from: DVec3, gain: f32, own: bool) {
    if setting!("SoundCaptions") < 0.5 || own || gain < 0.03 {
        return;
    }
    let Some(text) = words(sound) else { return };
    let Ok(mut g) = LINES.lock() else { return };
    if let Some(l) = g.iter_mut().find(|l| l.text == text && l.from.distance(from) < 400.0) {
        l.from = from;
        l.left = LAST;
        return;
    }
    if g.len() >= MOST {
        g.remove(0);
    }
    g.push(Line { text, from, left: LAST });
}

pub fn reset_level() {
    if let Ok(mut g) = LINES.lock() {
        g.clear();
    }
    set_target(None);
}

/// The lines to show, the side each comes from marked (HUD, every frame).
pub fn captions(dt: f32, ear: DVec3, yaw: f64) -> Vec<(String, [u8; 3])> {
    let Ok(mut g) = LINES.lock() else { return Vec::new() };
    if g.is_empty() {
        return Vec::new();
    }
    for l in g.iter_mut() {
        l.left -= dt;
    }
    g.retain(|l| l.left > 0.0);
    g.iter()
        .map(|l| {
            let d = l.from - ear;
            // Clockwise from straight ahead.
            let a = (d.y.atan2(d.x) - yaw + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI;
            let near = d.truncate().length() < 60.0;
            let t = if near || a.abs() < 0.4 {
                format!("^ {}", l.text)
            } else if a.abs() > 2.6 {
                format!("v {}", l.text)
            } else if a > 0.0 {
                format!("{} >>", l.text)
            } else {
                format!("<< {}", l.text)
            };
            let k = (l.left / 0.6).min(1.0);
            (t, [(235.0 * k) as u8, (235.0 * k) as u8, (235.0 * k) as u8])
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_latched_key_holds_from_press_to_press() {
        let mut keys = ButtonInput::<KeyCode>::default();
        let mut l = Latch::default();
        let k = KeyCode::KeyQ;
        // Pressed and let go: held.
        keys.press(k);
        l.step(&mut keys, k, true);
        assert!(keys.pressed(k) && keys.just_pressed(k));
        keys.reset_all();
        l.step(&mut keys, k, true);
        assert!(keys.pressed(k) && !keys.just_pressed(k));
        // Pressed again: let go, once, though the finger is still on it.
        keys.reset_all();
        keys.press(k);
        l.step(&mut keys, k, true);
        assert!(!keys.pressed(k) && keys.just_released(k) && !keys.just_pressed(k));
        keys.reset_all();
        keys.press(k);
        keys.clear_just_pressed(k);
        l.step(&mut keys, k, true);
        assert!(!keys.pressed(k) && !keys.just_released(k));
        // Switched off: the key itself.
        keys.reset_all();
        keys.press(k);
        l.step(&mut keys, k, false);
        assert!(keys.just_pressed(k));
    }

    #[test]
    fn captions_name_sounds_and_sides() {
        assert_eq!(words("DeusExSounds.Weapons.PistolFire"), Some("Gunfire"));
        assert_eq!(words("DeusExSounds.Weapons.StealthPistolFire"), Some("Muffled shot"));
        assert_eq!(words("DeusExSounds.Generic.LargeExplosion1"), Some("Explosion"));
        assert_eq!(words("MoverSFX.Door.WoodDoorOpen"), Some("Door"));
        assert_eq!(words("DeusExSounds.UserInterface.Menu_Press"), None);
        LINES.lock().unwrap_or_else(|e| e.into_inner()).push(Line { text: "Door", from: DVec3::new(0.0, 500.0, 0.0), left: 1.0 });
        // Unreal's yaw 0 looks along +X with +Y on the right.
        assert_eq!(captions(0.0, DVec3::ZERO, 0.0)[0].0, "Door >>");
        assert_eq!(captions(0.0, DVec3::ZERO, std::f64::consts::PI)[0].0, "<< Door");
        LINES.lock().unwrap_or_else(|e| e.into_inner()).clear();
    }
}
