//! The settings a menu offers: from the game's own choice classes and ours.

use super::*;

#[derive(Clone, Debug)]
pub(super) enum ChoiceKind {
    /// enumText values.
    Enum(Vec<String>),
    /// ticks, start, end, tick labels.
    Slider { ticks: i32, start: f32, end: f32, labels: Vec<String> },
    /// MenuUIChoiceAction: open a screen (invoke) or a custom action.
    Action { action: u8, invoke: String },
}

#[derive(Clone, Debug)]
pub(super) struct Choice {
    /// Settings key (the class name after "MenuChoice_").
    pub(super) key: String,
    pub(super) label: String,
    pub(super) help: String,
    pub(super) kind: ChoiceKind,
    pub(super) value: f32,
    /// Value when the screen opened (CancelSetting restores it).
    pub(super) saved: f32,
    /// MenuUIChoiceEnum.defaultInfoWidth / PosX, choiceControlPosX, buttonVerticalOffset.
    pub(super) info_w: i32,
    pub(super) info_x: i32,
    pub(super) control_x: i32,
    pub(super) voff: i32,
    /// Shown as a drop-down list (ours: screen resolution, display mode) instead of click-to-cycle.
    pub(super) dropdown: bool,
}

pub const RESOLUTIONS: &[(u32, u32)] = &[
    (640, 480), (800, 600), (1024, 768), (1152, 864), (1280, 720), (1280, 800), (1280, 960), (1280, 1024),
    (1366, 768), (1440, 900), (1600, 900), (1600, 1200), (1680, 1050), (1920, 1080), (1920, 1200), (2560, 1080),
    (2560, 1440), (3440, 1440), (3840, 2160),
];

pub(super) fn choice(assets: &mut RuntimeAssets, class: &str) -> Choice {
    let d = assets.classes.defaults(class);
    let mut key = class.trim_start_matches("MenuChoice_").to_string();
    if let Some(c) = tnm_choice(&d, class, &mut key) {
        return c;
    }
    let enums: Vec<String> = indexed(&d, "enumText")
        .into_iter()
        .filter_map(|(_, v)| match v {
            Value::Str(s) if !s.is_empty() => Some(s.clone()),
            _ => None,
        })
        .collect();
    let mut kind = if find(&d, "numTicks").is_some() {
        let ticks = pint(&d, "numTicks", 11).max(2);
        let start = pfl(&d, "startValue", 0.0);
        let end = pfl(&d, "endValue", 10.0);
        let labels: Vec<String> = match key.as_str() {
            "MusicVolume" | "SoundVolume" | "SpeechVolume" => {
                let mut v: Vec<String> = (0..11).map(|i| i.to_string()).collect();
                v[0] = pstr(&d, "VolumeOffText");
                v[10] = pstr(&d, "VolumeMaxText");
                v
            }
            "MouseSensitivity" => (1..11).map(|i| i.to_string()).collect(),
            "EffectsChannels" => (4..17).map(|i| i.to_string()).collect(),
            "LogTimeoutValue" => {
                let s = pstr(&d, "msgSecond");
                (0..19).map(|i| format!("{:.1}{s}", 1.0 + i as f32 * 0.5)).collect()
            }
            _ => Vec::new(),
        };
        ChoiceKind::Slider { ticks, start, end, labels }
    } else if find(&d, "Action").is_some() || find(&d, "Invoke").is_some() {
        ChoiceKind::Action { action: pint(&d, "Action", 0) as u8, invoke: short(&ppath(&d, "Invoke")) }
    } else {
        ChoiceKind::Enum(enums)
    };
    // Lists the menus fill in at run time.
    match key.as_str() {
        "MenuColor" => kind = ChoiceKind::Enum(crate::menuui::menu_themes().iter().map(|s| s.to_string()).collect()),
        "HUDColor" => kind = ChoiceKind::Enum(crate::menuui::hud_themes().iter().map(|s| s.to_string()).collect()),
        "Resolution" => kind = ChoiceKind::Enum(RESOLUTIONS.iter().map(|(w, h)| format!("{w}x{h}")).collect()),
        "SampleRate" | "SoundQuality" => {}
        _ => {}
    }
    let value = crate::settings::get(&key);
    Choice {
        label: pstr(&d, "actionText"),
        help: pstr(&d, "helpText"),
        kind,
        value,
        saved: value,
        info_w: pint(&d, "defaultInfoWidth", 77),
        info_x: pint(&d, "defaultInfoPosX", 270),
        control_x: pint(&d, "choiceControlPosX", 270),
        voff: pint(&d, "buttonVerticalOffset", 0),
        dropdown: key == "Resolution",
        key,
    }
}

/// A choice's value as the setting keeps it (The Nameless Mod's sensitivity list is a step number).
pub(super) fn setting_value(c: &Choice) -> f32 {
    if c.key == "MouseSensitivity" && matches!(c.kind, ChoiceKind::Enum(_)) {
        let t = c.value.round();
        return if t < 9.0 { (t + 1.0) / 10.0 } else { t - 8.0 };
    }
    c.value
}

/// Our own choice: HUD Scale on the Display screen.
pub(super) fn hud_scale_choice() -> Choice {
    let v = setting!("HUDScale");
    Choice {
        key: "HUDScale".into(),
        label: "|&HUD Scale".into(),
        help: "Size of the HUD, menus, inventory and computers: Medium is the original's (whole multiples, crisp pixels); Large fills the screen (best on a Steam Deck); Small is a step smaller.".into(),
        kind: ChoiceKind::Enum(vec!["Small".into(), "Medium".into(), "Large".into()]),
        value: v,
        saved: v,
        info_w: 77,
        info_x: 270,
        control_x: 270,
        voff: 0,
        dropdown: false,
    }
}

/// Ours, in place of Toggle Full-Screen Mode: Full Screen (exclusive), Windowed, or Borderless (a screen-sized
/// window without borders, so alt-tab and clicking out behave).
pub(super) fn display_mode_choice() -> Choice {
    let v = setting!("DisplayMode");
    Choice {
        key: "DisplayMode".into(),
        label: "|&Display Mode".into(),
        help: "Full Screen takes the monitor; Windowed is a normal window; Borderless fills the screen as a window, so alt-tab and clicking out work smoothly.".into(),
        kind: ChoiceKind::Enum(DISPLAY_MODES.iter().map(|s| s.to_string()).collect()),
        value: v,
        saved: v,
        info_w: 110,
        info_x: 270,
        control_x: 270,
        voff: 0,
        dropdown: true,
    }
}

pub const DISPLAY_MODES: [&str; 3] = ["Full Screen", "Windowed", "Borderless"];

/// Ours: Vertical Sync on the Display screen.
pub(super) fn vsync_choice() -> Choice {
    let mut c = display_mode_choice();
    c.key = "VSync".into();
    c.label = "|&Vertical Sync".into();
    c.help = "Wait for the monitor's refresh before showing each frame: no tearing, frame rate capped at the refresh rate. Off: as many frames as the PC can draw.".into();
    c.kind = ChoiceKind::Enum(vec!["Disabled".into(), "Enabled".into()]);
    c.value = setting!("VSync");
    c.saved = c.value;
    c.dropdown = false;
    c
}

impl Choice {
    pub(super) fn slider_tick(&self) -> i32 {
        match &self.kind {
            ChoiceKind::Slider { ticks, start, end, .. } => {
                let t = ((self.value - start) / (end - start).max(1e-6) * (*ticks - 1) as f32).round() as i32;
                t.clamp(0, ticks - 1)
            }
            _ => 0,
        }
    }
    pub(super) fn set_tick(&mut self, t: i32) {
        if let ChoiceKind::Slider { ticks, start, end, .. } = &self.kind {
            let t = t.clamp(0, ticks - 1);
            self.value = start + (end - start) * t as f32 / (*ticks - 1) as f32;
        }
    }
    pub(super) fn value_text(&self) -> String {
        match &self.kind {
            ChoiceKind::Enum(v) => v.get(self.value as usize).cloned().unwrap_or_default(),
            ChoiceKind::Slider { labels, .. } => {
                let t = self.slider_tick() as usize;
                labels.get(t).cloned().unwrap_or_else(|| format!("{:.2}", self.value))
            }
            ChoiceKind::Action { .. } => String::new(),
        }
    }
    /// CycleNextValue / CyclePreviousValue.
    pub(super) fn cycle(&mut self, dir: i32) {
        match &self.kind {
            ChoiceKind::Enum(v) => {
                let n = v.len().max(1) as i32;
                self.value = (self.value as i32 + dir).rem_euclid(n) as f32;
            }
            ChoiceKind::Slider { ticks, .. } => {
                let t = (self.slider_tick() + dir).rem_euclid(*ticks);
                self.set_tick(t);
            }
            ChoiceKind::Action { .. } => {}
        }
    }
}

/// Ours: the Enhancements screen - Controller Bindings, the gamepad options (ROADMAP Phase 0.1 / 0.2), Debug Mode.
pub(super) fn enhancement_choices() -> Vec<Choice> {
    let _e = |key: &str, label: &str, help: &str, values: &[&str]| {
        let v = crate::settings::get(key);
        Choice {
            key: key.into(),
            label: label.into(),
            help: help.into(),
            kind: ChoiceKind::Enum(values.iter().map(|s| s.to_string()).collect()),
            value: v,
            saved: v,
            info_w: 98,
            info_x: 270,
            control_x: 270,
            voff: 0,
            dropdown: false,
        }
    };
    vec![
        Choice {
            key: "PadBindings".into(),
            label: "|&Controller Bindings".into(),
            help: "Assign the gamepad's buttons to actions.".into(),
            kind: ChoiceKind::Action { action: 1, invoke: "MenuScreenPadBindings".into() },
            value: 0.0,
            saved: 0.0,
            info_w: 98,
            info_x: 270,
            control_x: 270,
            voff: 0,
            dropdown: false,
        },
        Choice {
            key: "PadLayout".into(),
            label: "|&Controller Layout".into(),
            help: "A picture of the gamepad with what each button does (your bindings).".into(),
            kind: ChoiceKind::Action { action: 1, invoke: "PadLayout".into() },
            value: 0.0,
            saved: 0.0,
            info_w: 98,
            info_x: 270,
            control_x: 270,
            voff: 0,
            dropdown: false,
        },
        Choice {
            key: "PadDualSense".into(),
            label: "|&DualSense Options".into(),
            help: "The DualSense's light bar, player lights, adaptive triggers, haptics and speaker.".into(),
            kind: ChoiceKind::Action { action: 1, invoke: "MenuScreenDualSense".into() },
            value: 0.0,
            saved: 0.0,
            info_w: 98,
            info_x: 270,
            control_x: 270,
            voff: 0,
            dropdown: false,
        },
        Choice {
            key: "PadOptions".into(),
            label: "Controller |&Options".into(),
            help: "Button icons and hints, look speed, deadzone, aim slowdown and the aug hotkey pages.".into(),
            kind: ChoiceKind::Action { action: 1, invoke: "MenuScreenPadOptions".into() },
            value: 0.0,
            saved: 0.0,
            info_w: 98,
            info_x: 270,
            control_x: 270,
            voff: 0,
            dropdown: false,
        },
        debug_mode_choice(),
    ]
}

/// Ours: Controller Options (under Enhancements).
pub(super) fn pad_option_choices() -> Vec<Choice> {
    let e = |key: &str, label: &str, help: &str, values: &[&str]| {
        let v = crate::settings::get(key);
        Choice {
            key: key.into(),
            label: label.into(),
            help: help.into(),
            kind: ChoiceKind::Enum(values.iter().map(|s| s.to_string()).collect()),
            value: v,
            saved: v,
            info_w: 98,
            info_x: 270,
            control_x: 270,
            voff: 0,
            dropdown: false,
        }
    };
    vec![
        e("PadGlyphs", "|&Button Icons", "Which controller's button icons the game shows: the connected one's, Xbox or PlayStation.", &["Automatic", "Xbox", "PlayStation"]),
        e("PadLookSensitivityH", "Controller |&Horizontal Sensitivity", "How fast the right stick turns the view left and right.", &["Very Slow", "Slow", "Normal", "Fast", "Very Fast"]),
        e("PadLookSensitivityV", "Controller |&Vertical Sensitivity", "How fast the right stick tilts the view up and down.", &["Very Slow", "Slow", "Normal", "Fast", "Very Fast"]),
        e("PadInvertLook", "|&Invert Controller Look", "Push the right stick up to look down.", &["Disabled", "Enabled"]),
        e("PadDeadzone", "Stick |&Deadzone", "How far a stick moves before it counts.", &["Very Small", "Small", "Normal", "Large", "Very Large"]),
        e("PadAimSlowdown", "|&Aim Assist", "The right stick turns more slowly while the crosshair is on an enemy; Slow + Pull also draws it gently toward one nearby (not against other players).", &["Disabled", "Slowdown", "Slow + Pull"]),
        e("PadAugPages", "Aug |&Hotkey Pages", "The D-pad toggles pages of three augmentations; tap the wheel button to turn the page, hold it for the wheel.", &["Disabled", "Enabled"]),
        e("PadHints", "Button |&Hints", "A bar at the bottom of menus and screens showing what the controller's buttons do there.", &["Disabled", "Enabled"]),
        e("PadFrobPrompt", "Button Prompts on |&Objects", "Show the Use button beside the name of what you're looking at (not in the original).", &["Disabled", "Enabled"]),
    ]
}

/// Ours: the DualSense screen (ROADMAP Phase 0.3), under Enhancements.
/// Match Settings: map, frag limit, time limit, what comes after a match, team auto-balance.
pub(super) fn match_choices() -> Vec<Choice> {
    let e = |key: &str, label: &str, help: &str, values: Vec<String>| {
        let v = crate::settings::get(key);
        Choice {
            key: key.into(),
            label: label.into(),
            help: help.into(),
            kind: ChoiceKind::Enum(values),
            value: v,
            saved: v,
            info_w: 140,
            info_x: 270,
            control_x: 270,
            voff: 0,
            dropdown: false,
        }
    };
    let n = |v: &[u32], unit: &str| v.iter().map(|x| if *x == 0 { "None".to_string() } else { format!("{x}{unit}") }).collect::<Vec<_>>();
    vec![
        e("DmMap", "|&Map", "The original's multiplayer map to play. Weapons are laid out so every part of it is worth fighting for: one GEP gun, one of each heavy weapon.", crate::deathmatch::maps().into_iter().map(|m| m.1).collect()),
        e("DmFragLimit", "|&Frag Limit", "Kills that win the match (the team's total in Team Deathmatch).", n(&crate::deathmatch::FRAG_LIMITS, " kills")),
        e("DmTimeLimit", "|&Time Limit", "Minutes until the match ends: the most kills wins.", n(&crate::deathmatch::TIME_LIMITS, " minutes")),
        e("DmAfter", "After the |&Match", "When a match ends and its results have shown: the next of the five maps, the same map again, or back to the room.", ["Next Map", "Same Map", "Back to Room"].iter().map(|s| s.to_string()).collect()),
        e("DmAutoBalance", "Team |&Auto-Balance", "Team Deathmatch: when one team is two players bigger, its next player to die joins the other.", ["Off", "On"].iter().map(|s| s.to_string()).collect()),
        {
            // The living level (living.rs): Full unless the host picked otherwise.
            let mut c = e(
                "DmLevel",
                "|&Level Activity",
                "The level's own security. Off: nothing. Light: cameras watch, and alarms show on everyone's screen who was seen armed in sight of them, in a security room or shooting near them. Full: also turrets and patrolling guards, who hunt whoever the alarm is about. Hack a security computer, camera or turret to make it yours for a while.",
                [crate::deathmatch::Activity::Off, crate::deathmatch::Activity::Light, crate::deathmatch::Activity::Full].iter().map(|a| a.name().to_string()).collect(),
            );
            if !crate::settings::has("DmLevel") {
                c.value = 2.0;
                c.saved = 2.0;
            }
            c
        },
        e(
            "DmLoadouts",
            "|&Loadouts",
            "Equal: every player's loadout is paid for out of the same points budget; unlocks only add choices. Full: no budget, for private rooms - whatever your character has unlocked.",
            ["Equal", "Full"].iter().map(|s| s.to_string()).collect(),
        ),
        {
            // On unless the host turned it off.
            let mut c = e(
            "DmDowned",
            "|&Downed State",
            "On: a blow from a non-lethal weapon (prod, baton, pepper spray, gas, tranquilizer darts) that would kill leaves a player down for 30 seconds instead. A teammate's medkit revives him, any hit finishes him, and a rival with a multitool can interrogate him to learn where everyone else is. Off: non-lethal kills are kills.",
            ["Off", "On"].iter().map(|s| s.to_string()).collect(),
        );
            if !crate::settings::has("DmDowned") {
                c.value = 1.0;
                c.saved = 1.0;
            }
            c
        },
        e(
            "DmRadar",
            "|&Sound Radar",
            "On: rivals' footsteps and gunfire show as marks round your crosshair, pointing where the sound came from. Crouching, walking slowly and silenced weapons stay off it. Off: you listen for yourself.",
            ["Off", "On"].iter().map(|s| s.to_string()).collect(),
        ),
    ]
}

/// Modern Match Settings > Mechanics: the Phase 3 switches (uniforms, Overwatch, lockdowns, framing, killphrases).
pub(super) fn mechanics_choices() -> Vec<Choice> {
    let e = |key: &str, label: &str, help: &str, on_by_default: bool| {
        let v = if crate::settings::has(key) { crate::settings::get(key) } else if on_by_default { 1.0 } else { 0.0 };
        Choice {
            key: key.into(),
            label: label.into(),
            help: help.into(),
            kind: ChoiceKind::Enum(vec!["Off".into(), "On".into()]),
            value: v,
            saved: v,
            info_w: 140,
            info_x: 270,
            control_x: 270,
            voff: 0,
            dropdown: false,
        }
    };
    vec![
        e(
            "DmUniforms",
            "|&Uniforms",
            "Use on a knocked-out guard takes his uniform: staff take you for one of them, rivals see a guard. Running, a weapon near guards or a restricted room makes staff suspicious, then blows the cover. A rival who looks at you closely, or has Vision running, sees who you are.",
            true,
        ),
        e(
            "DmOverwatch",
            "|&Overwatch",
            "Security computers are Overwatch seats: every camera live, the turrets, the doors nearby, and the guards sent after a rival the cameras see. Your body stays in the room - a hit throws you out, and a multitool or an EMP blast cuts the seat's power.",
            true,
        ),
        e(
            "DmLockdowns",
            "|&Lockdowns",
            "From an Overwatch seat, seal a sector: its doors shut and lock and its gas, steam, fire or current runs for half a minute, then a cooldown. A multitool forces a sealed door; a hazmat suit takes most of the hazard.",
            true,
        ),
        e(
            "DmFraming",
            "|&Framing",
            "Weapons are registered to their owners and a dying player drops his. Guards who find a body blame the owner of a gun lying beside it, else whoever did it; a gun lying about on its own makes its owner suspicious.",
            true,
        ),
        e(
            "DmKillphrases",
            "|&Killphrases",
            "Every player has a three-word phrase, new each life. Its words hide in datacubes, intercepted messages at the security computers and interrogations. Know all three and say them to his face (Use on him): he dies at once.",
            true,
        ),
    ]
}

/// Classic Match Settings = MenuScreenHostGame's choices (map, victory type and value, friendly fire; and for the
/// customizable game types the starting skill points / level / augmentations and what a kill brings). Values are
/// stored as the choice's index (deathmatch::classic_rules_from_settings turns them into numbers).
pub(super) fn classic_match_choices(game: crate::deathmatch::ClassicGame) -> Vec<Choice> {
    let d = crate::deathmatch::ClassicRules::of(game);
    let e = |key: &str, label: &str, help: &str, values: Vec<String>, dflt: f32| {
        let v = if crate::settings::has(key) { crate::settings::get(key) } else { dflt };
        let v = v.clamp(0.0, values.len().saturating_sub(1) as f32);
        Choice {
            key: key.into(),
            label: label.into(),
            help: help.into(),
            kind: ChoiceKind::Enum(values),
            value: v,
            saved: v,
            info_w: 140,
            info_x: 270,
            control_x: 270,
            voff: 0,
            dropdown: false,
        }
    };
    let nums = |n: std::ops::RangeInclusive<i32>, step: i32| n.map(|x| (x * step).to_string()).collect::<Vec<_>>();
    let mut v = vec![
        e("DmMap", "|&Map", "The multiplayer map to play (Server Map).", crate::deathmatch::maps().into_iter().map(|m| m.1).collect(), 0.0),
        e("CmpVictory", "|&Victory Type", "Kill Limit: the first to the kills wins. Time Limit: the most kills when the clock runs out.", vec!["Kill Limit".into(), "Time Limit".into()], 0.0),
        e("CmpScore", "Victory |&Value", "Kills to win, or minutes to play.", nums(1..=40, 1), (d.score_to_win.clamp(1, 40) - 1) as f32),
    ];
    if game.team() && game.customizable() {
        v.push(e("CmpFriendly", "|&Friendly Fire", "How much of a hit on a teammate counts.", (0..=10).map(|x| format!("{}%", x * 10)).collect(), (d.friendly_fire * 10.0).round()));
    }
    if game.customizable() {
        v.push(e("CmpSkillLevel", "Starting Skill |&Level", "Every skill starts at this level.", vec!["Trained".into(), "Advanced".into(), "Master".into()], (d.skill_level - 1).clamp(0, 2) as f32));
        v.push(e("CmpSkillsAvail", "Starting |&Skill Points", "Skill points to spend (Skill menu key) at the start.", nums(0..=20, 500), (d.skills_avail / 500).clamp(0, 20) as f32));
        v.push(e("CmpSkillsPerKill", "Skill Points per |&Kill", "Skill points a kill brings.", nums(0..=20, 500), (d.skills_per_kill / 500).clamp(0, 20) as f32));
        v.push(e("CmpInitialAugs", "Starting |&Augmentations", "Augmentations installed at the start, in the preferred order.", nums(0..=9, 1), d.initial_augs.clamp(0, 9) as f32));
        v.push(e("CmpAugsPerKill", "Augmentation |&Bonus", "Augmentations a kill brings.", nums(0..=9, 1), d.augs_per_kill.clamp(0, 9) as f32));
    }
    v
}

pub(super) fn dualsense_choices() -> Vec<Choice> {
    let e = |key: &str, label: &str, help: &str, values: &[&str]| {
        let v = crate::settings::get(key);
        Choice {
            key: key.into(),
            label: label.into(),
            help: help.into(),
            kind: ChoiceKind::Enum(values.iter().map(|s| s.to_string()).collect()),
            value: v,
            saved: v,
            info_w: 98,
            info_x: 270,
            control_x: 270,
            voff: 0,
            dropdown: false,
        }
    };
    vec![
        e("PadLightbar", "|&Light Bar", "The light bar shows your health: green, through yellow, to red (it pulses when you're nearly dead).", &["Off", "Health"]),
        e("PadPlayerLeds", "|&Player Lights", "The five lights under the touchpad: your bioelectric energy, the usual player-one light, or off.", &["Bioenergy", "Player One", "Off"]),
        e("PadTriggers", "|&Adaptive Triggers", "Trigger resistance by weapon: a pistol's click, a rifle's heavy break, a launcher's wall; it buzzes in automatic fire and goes dead when the clip is empty.", &["Off", "Light", "Full"]),
        e("PadHaptics", "|&Haptics", "HD haptics (USB only) play footsteps by surface, shots, blasts and the side you're hit from; Classic Rumble uses the motors.", &["Classic Rumble", "HD (USB)"]),
        e("PadHapticSteps", "|&Footstep Haptics", "Feel your footsteps through the controller (HD haptics: by surface).", &["Disabled", "Enabled"]),
        e("PadRumble", "Rumble |&Strength", "How strongly the controller vibrates (every controller).", &["Off", "Low", "Normal", "Strong"]),
        e("PadSpeaker", "Infolinks Through |&Speaker", "Infolink transmissions play through the DualSense's speaker (USB only).", &["Disabled", "Enabled"]),
        e("PadSpeakerVolume", "Speaker |&Volume", "The DualSense speaker's volume.", &["Low", "Normal", "High"]),
    ]
}

/// Ours: Debug Mode on the Enhancements screen.
pub(super) fn debug_mode_choice() -> Choice {
    let v = setting!("DebugMode");
    Choice {
        key: "DebugMode".into(),
        label: "|&Debug Mode".into(),
        help: "Developer cheats and readouts: the spawn menu (Insert), the debug unlock (Page Up), god mode and the info text in the corner.".into(),
        kind: ChoiceKind::Enum(vec!["Disabled".into(), "Enabled".into()]),
        value: v,
        saved: v,
        info_w: 77,
        info_x: 270,
        control_x: 270,
        voff: 0,
        dropdown: false,
    }
}
