//! Accessibility (Settings > Game Options > Accessibility..., and a group in Enhancements). All off by default; the
//! Classic / Modern switch leaves them alone, since they're about the player and not the look:
//! - **Subtitle Size**: conversation, bark and infolink text 1.5x or 2x as big.
//! - **Subtitle Backing**: a dark box behind barks, infolinks and first-person conversations.
//! - **Sound Captions**: what can be heard in the world, written with the side it comes from.
//! - **Colour-Blind Mode**: the red / green of the crosshair, health and meters becomes orange / blue, and the picture's
//!   colours are shifted so what a red-, green- or blue-blind eye would lose shows (daltonization, shaders/gamma.wesl).
//! - **Screen Flashes** and **Camera Shake**: full, reduced or off.
//! - **Controller Aim Assist**: the stick slows on an enemy; at the higher step it's also drawn gently toward him.

use bevy::math::{DVec3, Vec2};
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
pub fn access_system(mut b: bevy::prelude::Query<&mut crate::dynlight::Brightness>) {
    crate::uicanvas::set_blind_palette(color_blind() > 0);
    let mode = color_blind() as f32;
    for mut b in &mut b {
        if b.pad0 != mode {
            b.pad0 = mode;
        }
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
