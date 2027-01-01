//! Player settings (the original's DeusEx.ini / User.ini values the menus edit), kept in settings.txt beside
//! the exe as `Key=Value` lines. Keys are the MenuChoice class names without the prefix (ObjectNames,
//! MusicVolume...) plus our own (HUDScale). Values are the choice's value as the menu stores it (enum index or
//! slider value). Game systems read them through the typed helpers below.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, RwLock};

static VALUES: RwLock<Option<Arc<BTreeMap<String, f32>>>> = RwLock::new(None);
/// What an overhaul's own options decide while it is played, in place of ours (scripts/options.rs).
static DECIDED: RwLock<BTreeMap<String, f32>> = RwLock::new(BTreeMap::new());
/// Bumped on every change so systems can re-apply cheaply.
static GENERATION: AtomicU64 = AtomicU64::new(1);

thread_local! {
    /// This thread's copy of the values and the generation it was taken at: `get` takes the lock only after a change
    /// (it runs hundreds of times a frame, and the lock was most of its cost on the Switch).
    static SNAPSHOT: std::cell::RefCell<(u64, Option<Arc<BTreeMap<String, f32>>>)> = const { std::cell::RefCell::new((0, None)) };
}

/// (key, default) for every setting; defaults are the original's (MenuChoice_* defaultValue, player defaults).
pub const DEFAULTS: &[(&str, f32)] = &[
    // Ours: the host's deathmatch match settings (Host Room > Match Settings; indices into deathmatch.rs lists).
    ("DmFragLimit", 4.0),
    ("DmTimeLimit", 2.0),
    ("DmMap", 2.0),
    ("DmAfter", 0.0),
    ("DmAutoBalance", 1.0),
    // Game options (MenuScreenOptions). Enabled/Disabled enums: 0 = Enabled.
    ("ObjectNames", 0.0),
    ("WeaponAutoReload", 0.0),
    ("GoreLevel", 1.0),
    ("Subtitles", 1.0),
    ("Crosshairs", 0.0),
    ("HUDAugDisplay", 1.0),
    ("UIBackground", 0.0),
    ("HeadBob", 0.0),
    ("LogTimeoutValue", 3.0),
    // Display.
    ("TextureColorBits", 1.0),
    ("WorldTextureDetail", 2.0),
    ("ObjectTextureDetail", 1.0),
    ("DetailTextures", 1.0),
    ("Decals", 1.0),
    ("Resolution", -1.0),
    ("FullScreen", 0.0),
    // Ours: 0 full screen, 1 windowed, 2 borderless.
    ("DisplayMode", 1.0),
    // Ours: vertical sync (1 on, 0 off).
    ("VSync", 1.0),
    ("AdjustBrightness", 0.5),
    // HUD size (ours): 0 small, 1 medium (the original's rule), 2 large.
    ("HUDScale", 1.0),
    ("FOV", 75.0),
    // The FOV was fitted to an ultrawide window once (weapons.rs first_wide_window).
    ("FOVFitted", 0.0),
    ("FPSLimit", 0.0),
    ("WelcomeSeen", 0.0),
    // Settings > Updates: 0 = releases, 1 = nightly builds; look for one when the main menu opens (1 on).
    ("UpdateChannel", 0.0),
    ("UpdateCheck", 1.0),
    // Sound.
    ("MusicVolume", 153.0),
    ("SoundVolume", 204.0),
    ("SpeechVolume", 255.0),
    ("EffectsChannels", 16.0),
    ("SampleRate", 2.0),
    ("SoundQuality", 1.0),
    ("ReverseStereo", 0.0),
    ("SurroundSound", 1.0),
    ("Use3DHardware", 1.0),
    // Controls.
    ("AlwaysRun", 0.0),
    ("ToggleCrouch", 1.0),
    ("InvertMouse", 1.0),
    ("MouseSensitivity", 3.0),
    // Colors.
    ("MenuTranslucency", 1.0),
    ("MenuColor", 10.0),
    ("HUDBordersVisible", 1.0),
    ("HUDBorderTranslucency", 1.0),
    ("HUDTranslucency", 1.0),
    ("HUDColor", 8.0),
    // Ours: the HUD / inventory screens take the menu theme's colours (1) until a HUD theme is picked (0).
    ("HUDFollowsMenu", 1.0),
    // DeusExPlayer.bAskedToTrain.
    ("AskedToTrain", 0.0),
    // DeusExPlayer.bConfirmSaveDeletes (0 = on).
    ("ConfirmSaveDeletes", 0.0),
    // Ours (Enhancements): developer cheats and readouts, 1 = enabled.
    ("DebugMode", 0.0),
    // DeusExPlayer.bQuotesEnabled (globalconfig): the credits' QUOTES easter egg, then the quotes after the credits.
    ("QuotesEnabled", 0.0),
    // Ours (Enhancements, gamepad): glyph set 0 auto / 1 Xbox / 2 PlayStation; stick deadzone and right-stick look
    // speed (steps 0..4); look invert; aim slowdown on enemies; D-pad aug hotkey pages instead of belt stepping.
    ("PadGlyphs", 0.0),
    ("PadDeadzone", 2.0),
    ("PadLookSensitivityH", 2.0),
    ("PadLookSensitivityV", 2.0),
    ("PadInvertLook", 0.0),
    ("PadAimSlowdown", 0.0),
    ("PadAugPages", 0.0),
    // Controller prompts: the hint bar on free-cursor screens (on), the Use glyph beside frob labels (off).
    ("PadHints", 1.0),
    ("PadFrobPrompt", 0.0),
    // Enhancement: Joe Wintergreen-style lip sync (smoother mouth tweens, visible blinks). On by default.
    ("SmoothLipSync", 1.0),
    // Small v2 enhancements (all off unless noted).
    ("NPCFiniteAmmo", 1.0),
    ("FloorConsumables", 0.0),
    ("LadderGrab", 0.0),
    ("NotesAutofill", 0.0),
    ("DialogueHotkeys", 0.0),
    ("InventorySort", 0.0),
    ("InventoryRotate", 0.0),
    ("HDInterface", 0.0),
    // Accessibility (access.rs).
    ("SubtitleSize", 0.0),
    ("SubtitleBacking", 0.0),
    ("SoundCaptions", 0.0),
    ("ColorBlind", 0.0),
    ("ScreenFlashes", 0.0),
    ("CameraShake", 0.0),
    ("ReadingSize", 0.0),
    ("ReadTime", 0.0),
    ("ReadAloud", 0.0),
    ("ReadAloudSpeed", 1.0),
    ("ConversationWait", 0.0),
    ("CrosshairSize", 0.0),
    ("CrosshairColor", 0.0),
    ("PeopleMarkers", 0.0),
    ("ItemMarkers", 0.0),
    ("MonoSound", 0.0),
    ("ScreenDistortion", 0.0),
    ("ToggleLean", 0.0),
    ("ToggleWalk", 0.0),
    ("ToggleFire", 0.0),
    ("ToggleAim", 0.0),
    ("OneHanded", 0.0),
    ("PadSwapSticks", 0.0),
    ("GameSpeed", 0.0),
    ("DamageTaken", 0.0),
    ("HackTime", 0.0),
    ("PersistentDebris", 0.0),
    ("DiscordPresence", 1.0),
    // v2 medium enhancements (all off unless noted).
    ("DTSEnergy", 0.0),
    ("BodyAlarms", 0.0),
    ("SmarterAI", 0.0),
    ("Perks", 0.0),
    ("DiegeticScreens", 0.0),
    ("LiveReactions", 0.0),
    ("AlertIndicators", 0.0),
    ("HudFade", 0.0),
    ("ConversationLight", 0.0),
    ("Upscaling", 0.0),
    // Phones' Render Resolution (upscale.rs cheap()): 0 = 100%, 1 = 67%, 2 = 59%, 3 = 50%, 4 = 33%.
    ("RenderScale", 0.0),
    ("Grass", 0.0),
    ("Trees", 0.0),
    ("ThrownNoise", 0.0),
    ("StrongBodyThrow", 0.0),
    ("SurfaceFootsteps", 0.0),
    ("WeaponInertia", 0.0),
    ("FlashlightCone", 0.0),
    ("MaterialSheen", 0.0),
    ("ModernGlass", 0.0),
    ("PadLayoutShown", 0.0),
    ("HudFadeShown", 0.0),
    ("BulletPenetration", 0.0),
    ("SmoothLean", 0.0),
    ("MeleeArc", 0.0),
    // Bug fixes: the ones that change nothing but the bug are on, the ones that change the balance off.
    ("FixSkillAwardOnce", 1.0),
    ("FixTurretAnimals", 1.0),
    ("FixBlastDoors", 0.0),
    ("FixGibLoot", 0.0),
    ("FixCarryJump", 0.0),
    // Optional bug fixes (on in the Modern preset); the bigger gameplay changes below are all off.
    ("OptionalFixes", 0.0),
    ("UnconsciousDeath", 0.0),
    ("NoisyObjects", 0.0),
    ("WeaponPointing", 0.0),
    ("RadarCloak", 0.0),
    ("NpcLimp", 0.0),
    ("BossResist", 0.0),
    ("LongFlares", 0.0),
    // Quality of life (all off).
    ("ToolCounts", 0.0),
    ("ItemCounts", 0.0),
    ("DuplicateKeys", 0.0),
    ("SearchedText", 0.0),
    ("RestrictedCombatMusic", 0.0),
    ("NoStrobeLights", 0.0),
    ("AmmoTotal", 0.0),
    ("AmmoMaxCyan", 0.0),
    ("ShowMaxStacks", 0.0),
    ("PickupSize", 0.0),
    ("StreamlinedRepairBot", 0.0),
    ("SmartBinoculars", 0.0),
    ("FasterInfolinks", 0.0),
    ("DropStacks", 0.0),
    // Rain and storms (storm.rs): 0 off, 1 steady rain, 2 dynamic.
    ("Weather", 0.0),
    // Shader-pack style water (reflections, water body, fine waves, rain rings): off.
    ("ModernWater", 0.0),
    // Classic water on to the horizon (water.rs open_sea): off.
    ("OpenSea", 0.0),
    ("WaterReflections", 0.0),
    ("RealtimeShadows", 0.0),
    ("ModernAim", 0.0),
    ("DiegeticScope", 0.0),
    ("EnhancedFX", 0.0),
    ("SkeletalCharacters", 0.0),
    ("Ragdolls", 0.0),
    ("FluidBlood", 0.0),
    ("RemasteredLighting", 0.0),
    ("ReliefMaps", 2.0),
    ("WorkerThreads", 0.0),
    ("MaterialSpecular", 1.0),
    ("EmissiveSurfaces", 0.0),
    ("BounceLight", 0.0),
    ("FineShadows", 0.0),
    ("WetGround", 0.0),
    ("Weathering", 0.0),
    ("LitWindows", 0.0),
    ("StatueLight", 0.0),
    ("HarbourLife", 0.0),
    ("FilmLook", 0.0),
    ("ContactShadows", 0.0),
    ("StreetDetail", 0.0),
    ("LivingInteriors", 0.0),
    ("Tonemapping", 0.0),
    ("Reflections", 0.0),
    ("EyeAdaptation", 0.0),
    ("RemasterGain", 1.0),
    ("RemasterAmbient", 0.0),
    ("AugGlows", 0.0),
    ("CoatCloth", 0.0),
    ("DiegeticHealing", 0.0),
    ("Screens3D", 0.0),
    ("Hud3D", 0.0),
    ("FirstPersonBody", 0.0),
    ("HurtPoses", 0.0),
    ("BodyWounds", 0.0),
    ("Dismemberment", 0.0),
    ("Elements", 0.0),
    ("Mantling", 0.0),
    ("Sprint", 0.0),
    ("CarryCover", 0.0),
    ("ThirdPerson", 0.0),
    ("ThirdPersonCamera", 0.0),
    ("OutfitBoxes", 0.0),
    ("AtmosphericFog", 0.0),
    ("LightHalos", 0.0),
    ("Skyline", 0.0),
    ("Bloom", 0.0),
    ("ModernVision", 0.0),
    ("AmbientOcclusion", 0.0),
    ("SoftShadows", 0.0),
    ("LightShafts", 0.0),
    ("FogVolumes", 0.0),
    ("Clouds", 0.0),
    ("ModernCoronas", 0.0),
    ("HQAudio", 0.0),
    ("SoundOcclusion", 0.0),
    ("RoomReverb", 0.0),
    ("Soundscape", 0.0),
    // Performance (ours, perf.rs): these defaults keep the PC's picture. SMAA, HDR render targets, the original
    // dynamic-light look (Lean Rendering off), static batching and skipping CPU work that changes nothing on.
    ("AntiAliasing", 1.0),
    ("HDRRendering", 1.0),
    ("LeanRendering", 0.0),
    // Still mesh-actor parts that share a material and a cell drawn as one mesh (batches.rs).
    ("StaticBatching", 1.0),
    // Lean Updates only leaves out work that changes nothing on screen, so it is on everywhere.
    ("LeanUpdates", 1.0),
    // The FPS Counter (fps.rs).
    ("FPSCounter", 0.0),
    // Mods (used only while the mod is on in the launcher): New Vision textures, HDTP item / decoration models,
    // HDTP characters. Taken up when the next map loads.
    ("HDTextures", 1.0),
    ("HDModels", 1.0),
    ("HDCharacters", 1.0),
    ("DdsCharacters", 1.0),
    ("DdsItems", 1.0),
    ("DdsWorld", 0.0),
    ("VisAttach", 1.0),
    // Augmentique: NPC outfits (iEquipNPCs: 0 none, 1 all but unique characters, 2 everyone); every outfit open
    // from the start even when GMDX Augmented's maps can be searched for them.
    ("AugNPCs", 1.0),
    ("AugAllOutfits", 0.0),
    // Lay D Denton: Human.bGaveNewGameTips (the checkbox tip is shown once).
    ("LDDPGaveNewGameTips", 0.0),
    // DualSense (ROADMAP Phase 0.3): light bar 0 off / 1 health; player LEDs 0 energy meter / 1 player one / 2 off;
    // adaptive triggers 0 off / 1 light / 2 full; haptics 0 classic rumble / 1 HD (USB); rumble strength 0 off ..
    // 3 strong (every pad); infolinks through the pad speaker (USB) and its volume 0..2.
    ("PadLightbar", 1.0),
    ("PadPlayerLeds", 0.0),
    ("PadTriggers", 2.0),
    ("PadHaptics", 1.0),
    // Footsteps through the haptics (on).
    ("PadHapticSteps", 1.0),
    ("PadRumble", 2.0),
    ("PadSpeaker", 0.0),
    ("PadSpeakerVolume", 1.0),
];

fn path() -> std::path::PathBuf {
    // DXVIEW_SETTINGS=<file>: another settings file (profile runs with the defaults use an empty one).
    if let Some(p) = std::env::var_os("DXVIEW_SETTINGS") {
        return p.into();
    }
    unreal_pkg::paths::data_dir().join("settings.txt")
}

fn ensure() {
    if VALUES.read().map(|v| v.is_some()).unwrap_or(false) {
        return;
    }
    let mut m: BTreeMap<String, f32> = DEFAULTS.iter().map(|(k, _)| (k.to_string(), default_of(k))).collect();
    if let Ok(t) = std::fs::read_to_string(path()) {
        for line in t.lines() {
            if let Some((k, v)) = line.split_once('=') {
                if let Ok(v) = v.trim().parse::<f32>() {
                    let k = k.trim();
                    m.insert(k.to_string(), v);
                }
            }
        }
    }
    if let Ok(mut w) = VALUES.write() {
        *w = Some(Arc::new(m));
    }
}

pub fn get(key: &str) -> f32 {
    let gen = GENERATION.load(Ordering::Acquire);
    SNAPSHOT
        .with(|s| {
            let mut s = s.borrow_mut();
            if s.0 != gen || s.1.is_none() {
                ensure();
                s.1 = VALUES.read().ok().and_then(|v| v.clone());
                if let (Some(m), Ok(d)) = (&mut s.1, DECIDED.read()) {
                    if !d.is_empty() {
                        Arc::make_mut(m).extend(d.iter().map(|(k, v)| (k.clone(), *v)));
                    }
                }
                s.0 = gen;
            }
            s.1.as_ref().and_then(|m| m.get(key).copied())
        })
        .or_else(|| platform_default(key))
        .or_else(|| DEFAULTS.iter().find(|d| d.0 == key).map(|d| d.1))
        .unwrap_or(0.0)
}

/// Whether settings.txt (or a menu since) has a value for this key.
pub fn has(key: &str) -> bool {
    ensure();
    VALUES.read().ok().is_some_and(|v| v.as_ref().is_some_and(|m| m.contains_key(key)))
}

/// Every setting whose key starts so.
pub fn with_prefix(start: &str) -> Vec<(String, f32)> {
    ensure();
    VALUES.read().ok().and_then(|v| v.as_ref().map(|m| m.iter().filter(|(k, _)| k.starts_with(start)).map(|(k, v)| (k.clone(), *v)).collect())).unwrap_or_default()
}

pub fn default_of(key: &str) -> f32 {
    platform_default(key).or_else(|| DEFAULTS.iter().find(|d| d.0 == key).map(|d| d.1)).unwrap_or(0.0)
}

/// Defaults that depend on the machine: on a Steam Deck the HUD starts Large (its 800p screen is small at arm's
/// length).
fn platform_default(key: &str) -> Option<f32> {
    // (Someone with a screen reader running couldn't find the option otherwise.)
    if key == "ReadAloud" && crate::voice::screen_reader() {
        return Some(2.0);
    }
    if crate::platform::phone() {
        // Phones and tablets: a Large HUD for small screens, the lean switches on, 16-bit HDR off (half the memory
        // traffic on a mobile GPU), 60 fps at most.
        let v = match key {
            "HUDScale" => 2.0,
            "LeanRendering" | "LeanUpdates" => 1.0,
            "HDRRendering" => 0.0,
            "FPSLimit" => 2.0,
            "DynamicResolution" => 1.0,
            // Mali: no 4x MSAA (with the depth prepass the multisampled targets leave the tile memory, the
            // bandwidth a tiler can least afford).
            "AntiAliasing" => {
                if crate::gpuinit::choices().msaa_default {
                    1.0
                } else {
                    0.0
                }
            }
            // Mali GPUs draw the world at two thirds of the screen's size (Render Resolution 67%).
            "RenderScale" => {
                if crate::gpuinit::choices().full_scale_default {
                    0.0
                } else {
                    1.0
                }
            }
            _ => return touch_default(key),
        };
        return Some(v);
    }
    if key == "FOV" {
        return Some(crate::weapons::default_fov(crate::weapons::window_aspect()));
    }
    if key == "HUDScale" && steam_deck() {
        return Some(2.0);
    }
    touch_default(key)
}

/// Touch controls' settings (touch.rs, android.rs gyro).
fn touch_default(key: &str) -> Option<f32> {
    Some(match key {
        "TouchLook" | "GyroSensitivity" => 2.0,
        "TouchLookSpeed" => 4.0,
        "TouchLookVertical" => 2.0,
        "TouchInvertY" => 0.0,
        // Fire With: 0 both buttons, 1 left, 2 right, 3 tapping the look side, 4 buttons and tapping.
        "TouchFire" => 0.0,
        "TouchSize" => 1.0,
        "TouchOpacity" => 2.0,
        "TouchVibrate" => 1.0,
        "GyroAim" => 0.0,
        _ => return None,
    })
}

/// Running on a Steam Deck: SteamOS sets SteamDeck=1 for games; otherwise the board is Valve's Jupiter (LCD) or
/// Galileo (OLED). DXVIEW_STEAMDECK=1 / 0 forces it.
pub fn steam_deck() -> bool {
    static DECK: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *DECK.get_or_init(|| {
        if let Ok(v) = std::env::var("DXVIEW_STEAMDECK") {
            return v == "1";
        }
        if std::env::var("SteamDeck").is_ok_and(|v| v == "1") {
            return true;
        }
        if !cfg!(target_os = "linux") {
            return false;
        }
        let read = |f: &str| std::fs::read_to_string(format!("/sys/devices/virtual/dmi/id/{f}")).unwrap_or_default();
        read("board_vendor").trim() == "Valve" && matches!(read("product_name").trim(), "Jupiter" | "Galileo")
    })
}

pub fn set(key: &str, v: f32) {
    ensure();
    if let Ok(mut w) = VALUES.write() {
        if let Some(m) = w.as_mut() {
            if m.get(key) != Some(&v) {
                Arc::make_mut(m).insert(key.to_string(), v);
                GENERATION.fetch_add(1, Ordering::Release);
            }
        }
    }
}

/// An overhaul's options changed: all it decides from now on.
pub fn decide(all: BTreeMap<String, f32>) {
    if let Ok(mut d) = DECIDED.write() {
        if *d != all {
            *d = all;
            GENERATION.fetch_add(1, Ordering::Release);
        }
    }
}

/// The overhaul being played has its own say in this setting.
pub fn decided(key: &str) -> bool {
    DECIDED.read().is_ok_and(|d| d.contains_key(key))
}

pub fn generation() -> u64 {
    GENERATION.load(Ordering::Relaxed)
}

/// Write settings.txt (SaveConfig).
pub fn save() {
    ensure();
    let Ok(r) = VALUES.read() else { return };
    let Some(m) = r.as_ref() else { return };
    let mut out = String::from("# Deus Ex rewrite settings (written by the Settings menus)\n");
    for (k, v) in m.iter() {
        out.push_str(&format!("{k}={v}\n"));
    }
    let _ = std::fs::write(path(), out);
}

// ---------------------------------------------------------------- typed views

// (Each reads its key through the per-call-site cache: these run every frame.)

pub fn object_names() -> bool {
    setting!("ObjectNames") < 0.5
}
pub fn auto_reload() -> bool {
    setting!("WeaponAutoReload") < 0.5
}
pub fn subtitles() -> bool {
    setting!("Subtitles") >= 0.5
}
/// Gore Level Low (GameInfo.bLowGore): no BloodDrop / BloodPool / BloodSplat / BloodSpurt.
pub fn low_gore() -> bool {
    setting!("GoreLevel") < 0.5
}
/// Augmentation Display (bHUDShowAllAugs): every installed aug on the HUD, or only the running ones.
pub fn hud_show_all_augs() -> bool {
    setting!("HUDAugDisplay") > 0.5
}
pub fn crosshairs() -> bool {
    setting!("Crosshairs") < 0.5
}
pub fn head_bob() -> bool {
    setting!("HeadBob") < 0.5
}
pub fn log_timeout() -> f32 {
    setting!("LogTimeoutValue")
}
pub fn always_run() -> bool {
    setting!("AlwaysRun") < 0.5
}
pub fn toggle_crouch() -> bool {
    setting!("ToggleCrouch") < 0.5 || crate::onehand::on()
}
pub fn invert_mouse() -> bool {
    setting!("InvertMouse") < 0.5
}
/// PlayerPawn.MouseSensitivity (default 3).
pub fn mouse_sensitivity() -> f32 {
    setting!("MouseSensitivity")
}
pub fn menu_translucent() -> bool {
    setting!("MenuTranslucency") >= 0.5
}
pub fn hud_borders() -> bool {
    setting!("HUDBordersVisible") >= 0.5
}
pub fn hud_border_translucent() -> bool {
    setting!("HUDBorderTranslucency") >= 0.5
}
pub fn hud_translucent() -> bool {
    setting!("HUDTranslucency") >= 0.5
}
/// UIBackground: 0 render the game (masked), 1 snapshot, 2 black.
pub fn ui_background() -> u8 {
    setting!("UIBackground") as u8
}
/// Volumes 0..1.
pub fn music_volume() -> f32 {
    setting!("MusicVolume") / 255.0
}
pub fn sound_volume() -> f32 {
    setting!("SoundVolume") / 255.0
}
pub fn speech_volume() -> f32 {
    setting!("SpeechVolume") / 255.0
}
/// Renderer gamma for the Brightness slider (0..1, default 0.5 = 1.15).
pub fn gamma() -> f32 {
    0.8 + 0.7 * setting!("AdjustBrightness")
}
/// Debug Mode (Enhancements): the spawn menu, debug unlock, god mode and the corner readout.
pub fn debug_mode() -> bool {
    setting!("DebugMode") >= 0.5 && !their!("bDisableConsoleAccess")
}
/// HUD size step: -1 small, 0 medium, +1 large.
pub fn hud_scale_step() -> i32 {
    setting!("HUDScale").round() as i32 - 1
}

#[cfg(test)]
mod tests {
    #[test]
    fn defaults_match_the_original_menus() {
        assert_eq!(super::default_of("MusicVolume"), 153.0);
        assert_eq!(super::default_of("MouseSensitivity"), 3.0);
        assert_eq!(super::default_of("LogTimeoutValue"), 3.0);
    }
}
