//! Settings > Enhancements: the grouped, searchable list.

use super::*;

/// Ours: Settings > Enhancements as one scrolling, searchable list of every option beyond the original (the
/// Controls screen's list art), so new v2 toggles never run out of rows. Labels carry their group ("Controller:",
/// "DualSense:") so a search finds a group. Click a selected row (or Enter, or Left / Right) to change it; action
/// rows open their screen. Applied on OK like the other settings screens.
pub(super) struct Enhance {
    pub(super) items: Vec<Choice>,
    pub(super) search: Edit,
    /// Selected row.
    pub(super) sel: Option<Row>,
    pub(super) scroll: i32,
    /// Groups ("Controller", "DualSense"...) opened out; the rest show as one collapsed row each.
    pub(super) open: std::collections::HashSet<String>,
    /// The Classic / Modern row at the top (remaster.rs): its state, whether it was flipped here, and the Modern
    /// values remembered when it went Classic (written on OK).
    pub(super) modern: bool,
    /// It has the Classic / Modern row (the Accessibility screen and Classic-only phones don't).
    pub(super) master: bool,
    pub(super) mode_changed: bool,
    pub(super) memory: Vec<(String, f32)>,
}

/// A row of the Enhancements list: a group's header (click / Enter opens or closes it) or one setting.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Row {
    /// Classic / Modern: every enhancement at once.
    Master,
    Group(usize),
    Item(usize),
}

/// The group of a "Group: Label" item, and the label without it.
pub(super) fn split_group(label: &str) -> (&str, &str) {
    label.split_once(": ").unwrap_or(("Other", label))
}

/// A "Group: Label" item of the Enhancements list.
/// Ours: the graphics options of the Enhancements list on the Display screen (DISPLAY_EXTRA) and its Advanced
/// screen (DISPLAY_ADVANCED), so they're found where players look for them. They stay on the Enhancements list too
/// (same setting, same choice), without the "Group: " prefix here.
pub(super) const DISPLAY_EXTRA: [&str; 4] = ["FPSLimit", "FOV", "Upscaling", "RenderScale"];

pub(super) const DISPLAY_ADVANCED: [&str; 8] = [
    "AntiAliasing", "HDRRendering", "RealtimeShadows", "StaticBatching", "LeanRendering", "LeanUpdates", "WorkerThreads",
    "FPSCounter",
];

/// Settings > Accessibility (access.rs): every option for players who need the game to be easier to see, hear, stand,
/// handle or keep up with, by what it's for - ours, and those of the other screens that belong with them.
pub(super) const ACCESSIBILITY: [(&str, &[&str]); 5] = [
    (
        "Seeing and Reading",
        &[
            "ReadAloud", "ReadAloudSpeed", "HUDScale", "ReadingSize", "SubtitleSize", "SubtitleBacking", "ColorBlind", "PeopleMarkers", "ItemMarkers", "CrosshairSize",
            "CrosshairColor", "ObjectNames",
        ],
    ),
    ("Hearing", &["Subtitles", "SoundCaptions", "MonoSound", "SpeechVolume", "SoundVolume", "MusicVolume"]),
    ("Motion and Flashes", &["ScreenFlashes", "NoStrobeLights", "CameraShake", "HeadBob", "ScreenDistortion", "FOV"]),
    (
        "Controls",
        &[
            "OneHanded", "KeyBindings", "PadBindings", "ToggleCrouch", "ToggleLean", "ToggleWalk", "ToggleAim", "ToggleFire", "MouseSensitivity", "PadAimSlowdown",
            "PadLookSensitivityH", "PadLookSensitivityV", "PadSwapSticks", "PadRumble", "TouchSize", "TouchFire",
        ],
    ),
    (
        "Pace and Difficulty",
        &["GameSpeed", "DamageTaken", "HackTime", "ReadTime", "ConversationWait", "LogTimeoutValue", "WeaponAutoReload", "LadderGrab", "NotesAutofill"],
    ),
];

/// Ours, Android only (touch::enabled): Settings > Touch Controls, the touch and gyro options on one screen.
pub(super) const TOUCH_SCREEN: [&str; 9] = [
    "TouchLookSpeed", "TouchLookVertical", "TouchInvertY", "TouchFire", "TouchSize", "TouchOpacity", "TouchVibrate",
    "GyroAim", "GyroSensitivity",
];

/// The Enhancements list's choices for these keys, in this order (missing ones - hidden on this platform - left out).
pub(super) fn enhancement_picks(keys: &[&str]) -> Vec<Choice> {
    let en = Enhance::new();
    keys.iter()
        .filter_map(|k| en.items.iter().find(|c| c.key == *k))
        .map(|c| {
            let mut c = c.clone();
            if let Some((_, rest)) = c.label.split_once(": ") {
                c.label = format!("|&{rest}");
            }
            c.info_w = c.info_w.max(110);
            c
        })
        .collect()
}

/// The Display screen's Advanced button (action 23 in its bar).
pub(super) const ACT_DISPLAY_ADVANCED: u8 = 23;

/// "Check Now" on the Updates screen.
pub(super) const CHECK_UPDATES: &str = "CheckUpdates";

/// "Edit Layout..." on the Touch Controls screen: closes the menus and starts the on-screen editor (touch.rs).
pub(super) const TOUCH_LAYOUT: &str = "TouchLayoutEditor";

pub(super) fn tag(mut c: Choice, group: &str) -> Choice {
    c.label = format!("{group}: {}", label(&c.label));
    c
}

impl Enhance {
    pub(super) fn new() -> Enhance {
        let mut items = Vec::new();
        Self::controller_items(&mut items);
        Self::toggle_items(&mut items);
        Self::mod_items(&mut items);
        Self::tnm_items(&mut items);
        Self::option_items(&mut items);
        Self::performance_items(&mut items);
        Self::hud_items(&mut items);
        Self::access_items(&mut items);
        if crate::touch::enabled() {
            Self::touch_items(&mut items);
        }
        // Classic-only phones (gpuinit::modern_capable): only the phone tier of Modern (remaster::GPU_FREE: play
        // and interface features that cost the GPU nothing) to turn on one by one, no mods.
        if crate::platform::classic_only() {
            items.retain(|c| !crate::remaster::modern_only(&c.key));
        }
        Enhance {
            items,
            search: Edit::new(40),
            sel: Some(if crate::platform::classic_only() { Row::Group(0) } else { Row::Master }),
            scroll: 0,
            open: Default::default(),
            modern: crate::remaster::is_modern(),
            master: !crate::platform::classic_only(),
            mode_changed: false,
            memory: Vec::new(),
        }
    }
    /// Controller and DualSense options (the Enhancements screen's old pad rows, Controller Options, DualSense Options).
    pub(super) fn controller_items(items: &mut Vec<Choice>) {
        for c in enhancement_choices() {
            if c.key == "PadOptions" || c.key == "PadDualSense" || c.key == "DebugMode" {
                continue;
            }
            items.push(tag(c, "Controller"));
        }
        items.extend(pad_option_choices().into_iter().map(|c| tag(c, "Controller")));
        items.extend(dualsense_choices().into_iter().map(|c| tag(c, "DualSense")));
    }
    /// The on / off enhancements: gameplay, interface, AI, visuals, fixes, quality of life, sound.
    pub(super) fn toggle_items(items: &mut Vec<Choice>) {
        for (key, group, lbl, help) in [
            ("NPCFiniteAmmo", "Gameplay", "NPC Ammo Runs Out", "Enemies use up their ammo and switch weapons (or to melee) when they run dry, as in the original. Off: endless ammo. They reload every clip either way."),
            ("FloorConsumables", "Gameplay", "Use Consumables From The Floor", "With no room in your inventory, a medkit, bioelectric cell, food or drink you pick up is used on the spot."),
            ("LadderGrab", "Gameplay", "Grab Ladders", "Use takes hold of a ladder and Jump lets go; on it, forward and back climb up and down."),
            ("NotesAutofill", "Gameplay", "Codes From Notes", "Keypad codes and computer logins you've noted are offered: Tab (pad: Y) types a keypad code or fills in a login."),
            ("DialogueHotkeys", "Interface", "Dialogue Hotkeys", "Number the first four conversation choices; keys 1-4 pick them."),
            ("InventorySort", "Interface", "Inventory Auto-Sort", "A Sort button on the inventory screen packs the items neatly, weapons first."),
            ("Screens3D", "Interface", "3D Screens", "On the Health and Augmentations screens JC himself stands in the original's frames instead of the flat figure: breathing, turning toward the cursor, with his wounds where he was hit and his augmentations glowing in his body, gold at rest and green at work. In the inventory, items are 3D models that turn under the cursor."),
            ("Hud3D", "Interface", "3D HUD", "Depth inside the original HUD's own windows: a small figure of JC in the health display, turning as you turn, each part colored by its health; the item in hand as a model in its belt slot; and the compass as a rounded drum."),
            ("HDInterface", "Interface", "HD Interface", "The HUD, menus, inventory, computers and conversations at your screen's own resolution: the original art with smooth edges, and its lettering redrawn sharp from the game's own largest font. Nothing moves or changes size."),
            ("InventoryRotate", "Interface", "Item Rotation", "Items can lie turned in the inventory grid: R or right click while dragging (the pad's X) turns one, R turns the selected item in place. A Pack button turns and rearranges everything to free the most room, Shift-click puts an item on the belt, and pickups that only fit turned go in turned. Controller: Y uses / equips the item under the cursor, LT drops it, LB / RB change screens."),
            ("PersistentDebris", "Visuals", "Casings And Blood Stay", "Shell casings never vanish, many more blood splats stay, and blood, bullet holes and casings are still there when you come back to a map or load a save."),
            ("DiscordPresence", "Interface", "Discord Rich Presence", "Show your location, mission and difficulty in Discord."),
            ("BodyAlarms", "AI", "Bodies Raise Alarms", "Guards who find a friend's body - dead or unconscious - run for the nearest alarm and then search the spot; with no alarm about they shout and others come to look."),
            ("Perks", "Gameplay", "Perks", "Small talents bought with skill points, most tied to a skill level: the Perks button on the Skills screen. Perks you own stay yours in the save while this is off."),
            ("SmarterAI", "AI", "Smarter AI", "GMDX's AI work plus our stealth: guards see better by difficulty and may open fire at once when they spot or hear you close by, wait a moment before shooting after losing you, lay down suppressive fire where you vanished, miss more against a moving target, strafe across your aim and pick new firing spots between shots, throw grenades when you're dug in, answer alarms from much farther away; cameras see farther and tell guards where you are. Ours: true darkness hides you beyond arm's reach, guards that searched in vain stay on edge, call each other over, and notice lights going out and doors opening."),
            ("HudFade", "Interface", "Combat HUD", "Out of combat the crosshair and the status displays (health, compass, ammo, belt, active augs) fade away; they come back at once in a fight, when you aim down the sights or at an enemy, fire, get hurt, are badly hurt or change weapons."),
            ("AlertIndicators", "AI", "Alert Indicators", "A small marker over a hostile guard's head: an eye filling as they grow suspicious, a question mark while they search, an exclamation mark in a fight."),
            ("StrongBodyThrow", "Gameplay", "Strong Body Throw", "A body you throw flies like a thrown crate and slides on when it lands. Off, it drops as in the original: half the throw speed, lying the way you face."),
            ("ThrownNoise", "AI", "Thrown Objects Make Noise", "Anything you throw is heard where it lands or bounces - further for heavy things - and armed guards in earshot go to look. Good for distractions."),
            ("SurfaceFootsteps", "AI", "Footsteps Louder On Hard Floors", "Carpet and grass muffle your steps, metal and water give you away; guards hear you by what you walk on."),
            ("WeaponInertia", "Visuals", "Weapon Inertia", "The weapon in your hands trails a little behind when you turn (GMDX's Viewmodel Inertia)."),
            ("ConversationLight", "Visuals", "Conversation Key Light", "A conversation held somewhere dark gets a soft light on the people in it, so you can see their faces. It lights only the people, fades in with the darkness and out when the talk ends, and guards don't see by it."),
            ("ModernGlass", "Visuals", "Modern Glass", "Window panes are frosted glass you can see, with their streaks catching the light, instead of a faint additive smear that leaves an empty-looking hole (the UNATCO HQ doors). (The map is loaded again.)"),
            ("MaterialSheen", "Visuals", "Material Properties", "Weapons and items in your hands catch the light by what they are made of: gun metal shines, plastic less, gloves and skin hardly at all."),
            ("FlashlightCone", "Visuals", "Flashlight Cone", "The flashlight augmentation casts a soft-edged cone with shadows from your shoulder instead of a pool of light where you look."),
            ("BulletPenetration", "Gameplay", "Bullets Through Thin Walls", "Bullets go on through thin wood (walls, doors) and breakable glass, doing less damage on the other side. Bulletproof glass stays bulletproof."),
            ("SmoothLean", "Gameplay", "Smooth Leaning", "Leaning eases in and out, works while crouch-walking, and at a corner your eyes lean on past where your body stops so you can peek."),
            ("MeleeArc", "Gameplay", "Melee Sweeps An Arc", "Knives, batons, prods and swords also hit whatever stands just to either side of your aim, at three quarters damage."),
            ("DTSEnergy", "Gameplay", "Dragon's Tooth Uses Bioenergy", "Each swing of the Dragon's Tooth sword costs 5 bioelectric energy; with none left the blade goes dark and won't swing (after GMDX)."),
            // GMDX bugfixes.
            ("FixSkillAwardOnce", "Fixes", "Skill Awards Pay Once", "A one-time skill point award set off by an event pays only once; in the original a repeated event paid again (GMDX / Shifter fix)."),
            ("FixTurretAnimals", "Fixes", "Turrets Ignore Animals", "Gun turrets don't waste their fire on rats, birds and dogs (GMDX fix)."),
            ("FixBlastDoors", "Fixes", "Explosions Break Strong Doors", "An explosion is dealt in five rings, so in the original no ring of even a big blast could beat a sturdy door's damage threshold. With this, a blast strong enough as a whole damages the door (GMDX fix; changes the balance)."),
            ("FixGibLoot", "Fixes", "Gibbed Bodies Drop Their Weapons", "Someone blown apart throws out the weapons they carried instead of losing them (GMDX / G-Flex fix; changes the balance)."),
            ("FixCarryJump", "Fixes", "Muscle Aug Jumps While Carrying", "With the Microfibral Muscle aug on you can jump while carrying heavier things, as the aug was meant to allow (GMDX fix; changes the balance)."),
            ("OptionalFixes", "Fixes", "Optional Fixes", "Dozens of the original's bugs fixed: misnamed mission flags (the Hong Kong ROM, the ship breach, the Vandenberg hazlab, Aimee's goal, Jock in Area 51), the ATM account-0 login, EMP'd robots taken as enemies, bot screens left open, the laser left on in conversations, the riot prod breaking crates, burning people left unconscious, barks under water, leather chair colours and more."),
            ("UnconsciousDeath", "Gameplay", "Unconscious Bodies Can Die", "Someone knocked out can still be killed: an explosion, fire or gas that reaches the body finishes them (changes the balance)."),
            ("NoisyObjects", "AI", "Using Things Makes Noise", "Doors, buttons, switches, lamps, taps and machines you use make a noise guards nearby hear."),
            ("WeaponPointing", "AI", "People Mind A Pointed Gun", "Friendly and neutral people you point a drawn weapon at, close up and in their view, complain."),
            ("RadarCloak", "Gameplay", "Thermoptic Camo Fools Machines", "Thermoptic camo also hides you from cameras, turrets, laser beams and mines, as Radar Transparency does; Cloak and Radar Transparency together get you through beams (changes the balance)."),
            ("NpcLimp", "AI", "Wounded Legs Slow People", "People with a crippled leg walk at 85% speed, with both legs crippled 70%."),
            ("BossResist", "Gameplay", "Stronger Gunther And Simons", "Gunther and Walton Simons shrug off tear gas and halon and take a third of explosive damage (changes the balance)."),
            ("LongFlares", "Gameplay", "Long-Burning Flares", "Flares burn for six minutes instead of thirty seconds."),
            // GMDX quality of life.
            ("ToolCounts", "Interface", "Tools Owned / Needed", "Locks and devices show how many lockpicks or multitools you have against how many they need, as 2/3 picks (GMDX)."),
            ("ItemCounts", "Interface", "Item Count Labels", "A stack of items lying about shows how many there are, as Medkit (3) (GMDX)."),
            ("DuplicateKeys", "Interface", "Show Duplicate Keys", "A nano key you already have on the ring is marked (Duplicate) (GMDX)."),
            ("SearchedText", "Interface", "Mark Searched Bodies", "Bodies you've already searched say [Searched] (GMDX)."),
            ("AmmoTotal", "Interface", "Ammo Display Shows Rounds", "The ammo display counts the rounds left instead of whole clips (GMDX's Accurate Ammo Display)."),
            ("AmmoMaxCyan", "Interface", "Show Full Ammo", "The ammo count turns cyan when you carry all you can of that ammo (GMDX)."),
            ("ShowMaxStacks", "Interface", "Show Stack Limits", "Inventory items show how many more you can carry, as Count: 3/15 (GMDX)."),
            ("PickupSize", "Interface", "No Room Message Shows Size", "When something won't fit, the message says how much room it needs, as [2x3] (GMDX)."),
            ("StreamlinedRepairBot", "Interface", "Streamlined Repair Bots", "A repair bot that is still recharging says how long it will be instead of opening its screen (GMDX)."),
            ("FasterInfolinks", "Interface", "Faster Infolinks", "Infolinks waiting their turn follow straight on, without the pause between them (GMDX)."),
            ("DropStacks", "Interface", "Drop Whole Stacks", "Shift + Drop on the inventory screen drops the whole stack at once (GMDX)."),
            ("SmartBinoculars", "Gameplay", "Scope Key Takes Out Binoculars", "With nothing in your hands, the scope key takes out the binoculars (GMDX's Smart Binocular Selection)."),
            ("HQAudio", "Sound", "Better Sound Playback", "Smoother playback of the game's sounds (finer resampling, even panning), and the rest of the sound steps back a little while someone is speaking."),
            ("SoundOcclusion", "Sound", "Sound Through Walls", "Sounds behind a wall are quieter and muffled; ones you can hear around a corner or through a doorway only a little."),
            ("RoomReverb", "Sound", "Room Reverb", "An echo shaped by where you are: long in big halls, short in corridors, faint outdoors, dull underwater."),
            ("Soundscape", "Sound", "Soundscape", "Far-off life around the open-air maps - dogs, gulls by the water, gusts of wind (more in the rain) - now and then, quietly, from the game's own sounds."),
            ("RestrictedCombatMusic", "Sound", "Combat Music Needs Two Attackers", "The combat music only starts when at least two enemies are fighting you, so one far-off guard doesn't set it off (GMDX)."),
            ("DiegeticScope", "Gameplay", "Diegetic Scope", "A zoomed rifle scope is a live lens in front of the eye instead of a black screen with a picture: the world stays in view around it, the reticle sits in the glass, and an untrained eye watches the picture wander under it."),
            ("ModernAim", "Gameplay", "Modern Aiming", "Shots go where your sights drift instead of scattering at random, and the crosshair follows that point; the accuracy brackets always show. Hold the scope key (Z or LT) with a weapon that has no scope to aim down the sights: steadier, a little zoom, walking pace."),
            ("SkeletalCharacters", "Visuals", "Skeletal Characters", "People get rebuilt bodies on a real skeleton (by the Machine God team): smooth joints and blending between moves, a face that lip-syncs, blinks and glances around. They keep the skins the original gives them. Characters the HD mods replace stay as they are."),
            ("LiveReactions", "Gameplay", "Live Reactions", "With Skeletal Characters on, people react to each hit: the living rock, twist and buckle where the shot lands, and with Ragdolls the dying stagger for their balance, clutch the wound, put their arms out as they fall and curl up before they go limp. Head shots and knock-outs drop them at once."),
            ("Ragdolls", "Gameplay", "Ragdolls", "With Skeletal Characters on, people go limp the moment they're killed or knocked out, thrown by the hit and carried by how they were moving, and fall against whatever is around them. Explosions still blow them apart."),
            ("FluidBlood", "Visuals", "Fluid Blood", "Hits throw droplets that fly and splatter where they land; on walls the blood runs down. The dead bleed out into a spreading pool, and explosions throw blood over everything near."),
            ("BodyWounds", "Visuals", "Wounds On Bodies", "With Skeletal Characters on, wounds are drawn on the skin exactly where shots went in (and came out): a dark opening, torn flesh, a stain soaking out and blood running down from it. Burns char, blows bruise. They stay on the skin in any pose."),
            ("Dismemberment", "Visuals", "Dismemberment", "With Skeletal Characters on, a killing shot heavy enough takes off what it hit: a head blown apart or knocked off, an arm or a leg. The part flies off trailing blood and the stump pumps blood for a while. Off with Low Gore."),
            ("HurtPoses", "Gameplay", "Hurt Poses", "With Skeletal Characters on, the wounded move like it: a badly hurt arm hangs, a hurt leg stiffens into a limp. JC's own body too."),
            ("FirstPersonBody", "Visuals", "First-Person Body", "With Skeletal Characters on, look down and see JC's body and legs under you; his arms show while a medkit is in hand."),
            ("DiegeticHealing", "Gameplay", "Diegetic Healing", "With a medkit in hand, hold Alt (controller: LT): JC stands before you as a hologram, each part colored by its health. His wounds show where he was hit, his heart beats faster the worse he is, and poison, drink or fire show on him. Move the medkit to a part and click to treat it. A plain click still heals the usual way."),
            ("AugGlows", "Visuals", "Aug Glows", "Running augmentations glow on JC's body where they sit: eyes, arms, legs, chest (in mirrors, third person and the first-person body)."),
            ("CoatCloth", "Visuals", "Coat Cloth", "With Skeletal Characters on, long coats swing and trail with the body's motion and fall around the legs instead of moving as one stiff piece."),
            ("EnhancedFX", "Visuals", "Enhanced Effects", "More particles: sparks off metal, dust off stone, splinters off wood and splashes off water where bullets hit; spark showers and rolling smoke from explosions; gun smoke that hangs in a room and lights up with every shot; dust shaken off ceilings; soft steam from gratings; a spray of blood on hits."),
            ("Elements", "Gameplay", "Elemental Reactions", "Electric shocks run through water to everyone standing in it (you too), people on fire set others they touch alight, and fire caught by someone in water goes out."),
            ("Sprint", "Gameplay", "Sprint and Stamina", "Your old running pace becomes your normal pace; hold Walk (Shift) or click the left stick to sprint faster. Sprinting uses stamina, shown on the right of the body display: it comes back slowly once you stop, and food tops it up. No sprinting while crouched, carrying, swimming or in the air."),
            ("Mantling", "Gameplay", "Mantling", "Jump at a ledge you can reach - up to about the height of your arms - and you climb onto it; jump at a low obstacle and you vault onto it. Not while crouched or carrying anything heavy."),
            ("CarryCover", "Gameplay", "Carried Objects As Cover", "A crate or anything else of some weight held in front of you stops the bullets meant for you, and takes the damage itself (it can break)."),
            ("ThirdPerson", "Gameplay", "Third Person View", "H switches between first person and a view of JC from behind (J swaps the side the camera sits on). The camera keeps out of walls and comes in closer while you aim with the scope key; first person is where you start. See Third Person Camera for how it turns."),
            ("ThirdPersonCover", "Gameplay", "Third-Person Cover", "In third person, leaning (Q / E) swaps the camera to that shoulder and peeks round the edge of the wall or corner beside you; your shots leave from where you peek. JC's body leans with it, crouched or standing."),
            ("MeleeBash", "Gameplay", "Melee Bash", "F swings the gun in your hands as a club: a short blow that can knock a guard out (heavier guns hit harder). Not while scoped, reloading or firing."),
            ("SmoothAnimation", "Visuals", "Smooth Animation", "People, JC's body and the weapon in your hands blend from one move to the next instead of snapping, and turn smoothly. Shots and blows still land on the original's frames."),
            ("PosableBodies", "Gameplay", "Posable Bodies", "With Ragdolls on, bodies are dragged instead of picked up: Use searches a body first, then takes hold of the part under the crosshair (a wrist, an ankle, the head, the collar) and drags it along limp behind you. Mouse wheel: nearer / further. Fire: a shove. Use: let go - the body stays as it lies, and guards find it where you left it."),
            ("AtmosphericFog", "Visuals", "Atmospheric Fog", "A thin night haze over distance, thicker in the rain, so far-off buildings and the skyline melt into the dark."),
            ("ModernCoronas", "Visuals", "Modern Coronas", "Lamps and lights get a soft bloom in the light's colour round a small bright core, sized to the lamp so it shrinks with distance, fading in and out smoothly, instead of the original's corona pictures."),
            ("LightHalos", "Visuals", "Light Halos", "The air around lamps glows softly with their colour, fading as you get close; brighter in the rain."),
            ("Bloom", "Visuals", "Glow And Bloom", "Glowing things - camera lenses and alarm lights, laser tripwires, nano canisters, JC's sunglasses - are brighter than white and bleed a soft glow into the dark around them."),
            ("ModernVision", "Visuals", "Modern Vision Augmentation", "The Vision Enhancement aug and night-vision goggles amplify light like real night vision: green grain, bright lights flare and blow out, and at the aug's higher levels warm bodies glow through the dark."),
            ("AmbientOcclusion", "Visuals", "Ambient Occlusion", "Corners, crevices, grates and the ground under crates and furniture darken a little (screen-space ambient occlusion), so things sit in the world instead of floating on it. Turns off MSAA (SMAA smooths the edges instead)."),
            ("SoftShadows", "Visuals", "Soft Shadows", "Real-time shadows are sharp where an object meets the ground and soften as they stretch away from it (contact hardening), the way shadows from a lamp do. Needs Real-Time Shadows."),
            ("LightShafts", "Visuals", "Light Shafts", "Beams of light in the air: the flashlight's cone, spotlights and the moonlight through windows and grates show in the haze."),
            ("FogVolumes", "Visuals", "Local Fog", "Low mist lying over the water in sewers and other indoor waterways, and a smoky haze in the bars and clubs that catches the light."),
            ("Clouds", "Visuals", "Night Clouds", "Volumetric clouds drifting over the open-air maps, lit by the moon and the city; in the rain they close into a dark overcast with lightning and thunder."),
            ("ModernWater", "Visuals", "Modern Water", "Water with real reflections of what's around it, a dark see-through body, fine wind waves, rain rings and glints from the lights - like a modern shader pack. See Water Reflections for how the reflections are made."),
            ("OpenSea", "Visuals", "Open Sea", "Without Modern Water: the sea runs on past the edge of the map to the horizon, in the original water's look, instead of fading into black before the walls at the map's edge. Costs almost nothing. (The map is loaded again.)"),
        ] {
            let mut c = debug_mode_choice();
            c.key = key.into();
            c.label = lbl.into();
            c.help = help.into();
            c.value = crate::settings::get(key);
            c.saved = c.value;
            items.push(tag(c, group));
        }
        {
            let mut c = debug_mode_choice();
            c.key = "DiegeticScreens".into();
            c.label = "Terminals In The World".into();
            c.help = "Computers, ATMs and keypads are used where they stand, their original interface on the monitor. Live (as Doom 3's screens): look at a computer's screen from close by and it comes up - the crosshair is its mouse, Fire clicks, your weapon lowers, and you can still look and walk; look away or walk off and it goes down. Keypads: Use, then aim at the buttons and Fire. Clicking a text field holds the keys for typing. Zoom In: the view moves in to the screen and the mouse has its own cursor; move it off the screen (or press Escape) to step away.".into();
            c.kind = ChoiceKind::Enum(vec!["Off".into(), "Live".into(), "Zoom In".into()]);
            c.value = setting!("DiegeticScreens");
            c.saved = c.value;
            items.push(tag(c, "Interface"));
        }
    }
    /// The Nameless Mod's own settings screen (tnmMenuTNMOptions): Trestkon's option flags, with the mod's labels.
    pub(super) fn tnm_items(items: &mut Vec<Choice>) {
        if !crate::tnmmode::active() {
            return;
        }
        for (var, lbl, help, dflt) in crate::tnmmode::options() {
            let key = crate::tnmmode::option_key(&var);
            let mut c = debug_mode_choice();
            c.value = if crate::settings::has(&key) { crate::settings::get(&key) } else { f32::from(u8::from(dflt)) };
            c.saved = c.value;
            c.key = key;
            c.label = lbl;
            c.help = help;
            items.push(tag(c, "The Nameless Mod"));
        }
        // TNMMenuScreenItemRefusal: kinds of items never to pick up (the first frob refuses, the second takes).
        for (var, ty, lbl) in crate::tnmmode::refusals() {
            let key = format!("Tnm.{var}");
            let mut c = debug_mode_choice();
            c.kind = ChoiceKind::Enum(vec!["Allowed".into(), "Refused".into()]);
            c.value = crate::settings::get(&key);
            c.saved = c.value;
            c.key = key;
            c.label = format!("{ty}: {lbl}");
            c.help = "Item Refusal: a refused kind of item is left lying the first time you try to pick one up; try again to take it anyway.".into();
            items.push(tag(c, "Item Refusal"));
        }
    }
    /// Mod switches (while the mod is on in the launcher), Augmentique's people / outfits, the weather.
    pub(super) fn mod_items(items: &mut Vec<Choice>) {
        // Mod switches, listed while the mod is on in the launcher.
        for (key, id, lbl, help) in [
            ("OutfitBoxes", "augmentique", "Outfit Boxes In The Original Maps", "Without GMDX's maps, Augmentique's outfits are hidden in boxes across the campaign - a few in a map, by a clothes rack, a couch or a chair - instead of all being open. Takes effect on the next start."),
            ("HDTextures", "newvision", "HD Textures (New Vision)", "New Vision's high-resolution textures on the world and on models. (The map is loaded again.)"),
            ("HDModels", "hdtp", "HD Items And Objects (HDTP)", "HDTP's detailed weapons, pickups and decorations. (The map is loaded again.)"),
            ("HDCharacters", "hdtp", "HD Characters (HDTP)", "HDTP's detailed people and their faces (not used while Helios dresses the people). (The map is loaded again.)"),
            ("DdsCharacters", "helios", "Helios Characters", "Helios's high-resolution textures on the original people, robots and animals, in place of HDTP's characters. (The map is loaded again.)"),
            ("DdsItems", "helios", "Helios Items And Decorations", "Helios's textures on items and decorations that keep their original models (HDTP's models keep their own). (The map is loaded again.)"),
            ("DdsWorld", "helios", "DDS World Textures", "Other DDS texture packs found beside Helios for walls, floors and the rest of the world (used in place of New Vision's where both have one). (The map is loaded again.)"),
            ("VisAttach", "visibleattachments", "Weapon Mods Shown (Visible Attachments)", "Scopes, silencers and lasers you fit show on the weapon. (The map is loaded again.)"),
        ] {
            if unreal_pkg::mods::active(id).is_none() {
                continue;
            }
            let mut c = debug_mode_choice();
            c.key = key.into();
            c.label = lbl.into();
            c.help = help.into();
            c.value = crate::settings::get(key);
            c.saved = c.value;
            items.push(tag(c, "Mods"));
        }
        if crate::augmentique::active() {
            let mut c = debug_mode_choice();
            c.key = "AugNPCs".into();
            c.label = "Outfits On People (Augmentique)".into();
            c.help = "People in the world wear random outfits: none, everyone but the main characters, or everyone. (The map is loaded again.)".into();
            c.kind = ChoiceKind::Enum(vec!["None".into(), "Generic People".into(), "Everyone".into()]);
            c.value = setting!("AugNPCs");
            c.saved = c.value;
            items.push(tag(c, "Mods"));
            let mut c = debug_mode_choice();
            c.key = "AugAllOutfits".into();
            c.label = "All Outfits Unlocked (Augmentique)".into();
            c.help = "Every outfit is in the Outfits screen from the start, instead of found in boxes in GMDX Augmented's maps. Takes effect on the next start.".into();
            c.value = setting!("AugAllOutfits");
            c.saved = c.value;
            items.push(tag(c, "Mods"));
        }
        {
            let mut c = debug_mode_choice();
            c.key = "Weather".into();
            c.label = "Weather".into();
            c.help = "Rain on the maps where it fits: New York, Hong Kong, the docks, a little over Paris. Dynamic lets storms build, break and pass, with wind, lightning that strikes, and (with Modern Water) a rising sea.".into();
            c.kind = ChoiceKind::Enum(vec!["Off".into(), "Steady Rain".into(), "Dynamic".into()]);
            c.value = setting!("Weather");
            c.saved = c.value;
            items.push(tag(c, "Visuals"));
        }
    }
    /// Settings with their own values: third person camera, FOV, frame cap, water reflections, worker threads,
    /// grass and trees, upscaling, shadows.
    pub(super) fn option_items(items: &mut Vec<Choice>) {
        {
            let mut c = debug_mode_choice();
            c.key = "ThirdPersonCamera".into();
            c.label = "Third Person Camera".into();
            c.help = "Free: the camera turns around JC with the mouse or right stick, he runs the way you push and turns to face it, faces where the camera looks while you aim or shoot, and fidgets when left alone. Shoulder: a fixed view over his shoulder that turns with him.".into();
            c.kind = ChoiceKind::Enum(vec!["Free".into(), "Shoulder".into()]);
            c.value = setting!("ThirdPersonCamera");
            c.saved = c.value;
            items.push(tag(c, "Gameplay"));
        }
        {
            let mut c = debug_mode_choice();
            c.key = "FOV".into();
            c.label = "Field of View".into();
            c.help = "How wide you see, in degrees across the screen (the original's DefaultFOV; 75 as it shipped, made for 4:3). Ultrawide screens start wider, so they see as much up and down as 16:9. The weapon in your hands keeps its own view, so it never stretches or shows its cut-off ends; scopes and binoculars zoom as before.".into();
            let vals: Vec<i32> = (60..=130).step_by(5).collect();
            c.kind = ChoiceKind::Slider {
                ticks: vals.len() as i32,
                start: 60.0,
                end: 130.0,
                labels: vals.iter().map(|v| if *v == 75 { "75 (original)".to_string() } else { v.to_string() }).collect(),
            };
            c.value = crate::weapons::base_fov();
            c.saved = c.value;
            items.push(tag(c, "Display"));
        }
        {
            let mut c = debug_mode_choice();
            c.key = "FPSLimit".into();
            c.label = "Frame Rate Cap".into();
            c.help = "The most frames a second the game draws. A cap keeps the frame rate steady and the graphics card cooler and quieter; Off lets it run as fast as it can (with Vertical Sync on, the monitor's refresh rate caps it anyway).".into();
            c.kind = ChoiceKind::Enum(crate::framecap::LABELS.iter().map(|s| s.to_string()).collect());
            c.value = setting!("FPSLimit");
            c.saved = c.value;
            items.push(tag(c, "Display"));
        }
        {
            let mut c = debug_mode_choice();
            c.key = "WorkerThreads".into();
            c.label = "CPU Worker Threads".into();
            c.help = "How many threads the game spreads its parallel work over. Auto uses one per processor core (half the hardware threads) and stops at 8, leaving the main and render threads their own cores: more threads only add overhead. Takes effect on the next start.".into();
            c.kind = ChoiceKind::Enum(crate::threads::STEPS.iter().map(|&n| if n == 0 { "Auto".to_string() } else { n.to_string() }).collect());
            c.value = crate::threads::step_index(setting!("WorkerThreads"));
            c.saved = c.value;
            items.push(tag(c, "Display"));
        }
        {
            let mut c = debug_mode_choice();
            c.key = "Grass".into();
            items.push(tag({
                let mut t = debug_mode_choice();
                t.key = "Trees".into();
                t.label = "Grown Trees".into();
                t.help = "The parks' flat card trees and bushes are replaced with grown ones: real branches and bark, clusters of leaves, swaying in the wind and casting shadows. Same size and place as the originals.".into();
                t.value = setting!("Trees");
                t.saved = t.value;
                t
            }, "Visuals"));
            items.push(tag({
                let mut t = debug_mode_choice();
                t.key = "Skyline".into();
                t.label = "3D Skyline".into();
                t.help = "The city round the map (New York, Hong Kong, Paris). Modern City: a night-time city in real 3D; in New York - towers standing where the original skyline photos have them, with lit windows, floodlit crowns, blinking roof lights and a waterfront with traffic, sinking into the haze when it rains. Original Photos (New York only): the photos themselves, cut into buildings at their own distances.".into();
                t.kind = ChoiceKind::Enum(vec!["Off".into(), "Modern City".into(), "Original Photos".into()]);
                t.value = setting!("Skyline");
                t.saved = t.value;
                t
            }, "Visuals"));
            c.label = "3D Grass".into();
            c.help = "Blades of grass grow out of the lawns, lit like the ground they stand on, swaying in the wind and pushed aside by whoever walks through them. Low: fewer blades and a shorter reach.".into();
            c.kind = ChoiceKind::Enum(vec!["Off".into(), "Low".into(), "High".into()]);
            c.value = setting!("Grass");
            c.saved = c.value;
            items.push(tag(c, "Visuals"));
        }
        {
            let mut c = debug_mode_choice();
            c.key = "Upscaling".into();
            c.label = "Upscaling".into();
            c.help = "Native AA smooths edges with temporal antialiasing at full resolution. Quality, Balanced, Performance and Ultra Performance draw the world at 1/1.5, 1/1.7, 1/2 or 1/3 the window's size and upscale it with an edge-aware filter (AMD FSR 1) and sharpening - more frames on slower graphics cards. The weapon, HUD and menus always stay at full resolution.".into();
            if cfg!(target_os = "macos") {
                c.help.push_str(" On a Mac there is no temporal antialiasing: Native AA only sharpens.");
            }
            c.kind = ChoiceKind::Enum(crate::upscale::NAMES.iter().map(|s| s.to_string()).collect());
            c.value = setting!("Upscaling");
            if crate::upscale::cheap() {
                // Phones: the screen's own size can't change, so this is the one resolution choice - the world drawn
                // smaller and stretched (upscale.rs cheap()).
                c.key = "RenderScale".into();
                c.label = "Render Resolution".into();
                c.help = "How many pixels the world is drawn with, as a share of the screen's. Lower runs faster on phones; the weapon, HUD and menus always stay sharp.".into();
                c.kind = ChoiceKind::Enum(crate::upscale::CHEAP_NAMES.iter().map(|s| s.to_string()).collect());
                c.value = setting!("RenderScale");
            }
            c.saved = c.value;
            items.push(tag(c, "Display"));
        }
        if crate::upscale::cheap() {
            let mut c = debug_mode_choice();
            c.key = "DynamicResolution".into();
            c.label = "Dynamic Resolution".into();
            c.help = "Below about 28 frames a second the world is drawn a little smaller still (down to 1/1.4 of Render Resolution on each side), and grows back once there is room again.".into();
            c.kind = ChoiceKind::Enum(vec!["Off".into(), "On".into()]);
            c.value = setting!("DynamicResolution");
            c.saved = c.value;
            items.push(tag(c, "Display"));
        }
        {
            let mut c = debug_mode_choice();
            c.key = "RealtimeShadows".into();
            c.label = "Real-Time Shadows".into();
            c.help = "People and objects cast moving shadows from the lamps around them, as dark as the light they block. Low uses the two strongest lights near you, High four.".into();
            c.kind = ChoiceKind::Enum(vec!["Off".into(), "Low".into(), "High".into()]);
            c.value = setting!("RealtimeShadows");
            c.saved = c.value;
            items.push(tag(c, "Visuals"));
        }
    }
    /// Performance switches (perf.rs) and Remastered Lighting (relight.rs).
    pub(super) fn performance_items(items: &mut Vec<Choice>) {
        // Performance (perf.rs): by default SMAA, HDR, Static Batching and Lean Updates are on, Lean Rendering off.
        for (key, lbl, help) in [
            ("AntiAliasing", "Anti-Aliasing", "Smooths the edges of the world and the weapon. SMAA filters the finished picture and costs little. 4x MSAA draws every edge at four times the detail: steadier wires and railings, for several times the cost. (With Ambient Occlusion or Upscaling on, MSAA gives way to SMAA or Upscaling's own.)"),
            ("HDRRendering", "HDR Rendering", "Draws the scene in 16-bit colour before it reaches the screen. Off draws it in 8-bit, half the memory traffic; the picture is the same except for faint differences where bright things show through glass. Glow And Bloom turns it back on."),
            ("StaticBatching", "Static Batching", "Draws decorations that stay put and share a texture as one mesh, so the CPU sends the GPU far fewer draws. Anything that moves or breaks is drawn on its own again."),
            ("LeanRendering", "Lean Rendering", "For slow GPUs: leaves out GPU work that adds nothing to the picture. Dynamic lights (muzzle flashes, fires, flares) light walls and floors as in the original, broad and flat."),
            ("LeanUpdates", "Lean Updates", "Leaves out CPU work that changes nothing on screen, such as redrawing windows that haven't changed and posing birds and rats nobody sees. On by default."),
            ("FPSCounter", "FPS Counter", "Shows frames per second and the average frame time in the top-right corner, over each half second."),
        ] {
            let mut c = debug_mode_choice();
            c.key = key.into();
            c.label = lbl.into();
            c.help = help.into();
            c.value = crate::settings::get(key);
            if key == "AntiAliasing" && !crate::platform::phone() {
                c.kind = ChoiceKind::Enum(vec!["Off".into(), "SMAA".into(), "4x MSAA".into()]);
            }
            c.saved = c.value;
            items.push(tag(c, "Performance"));
        }
        // Remastered lighting (relight.rs): applied when the map next loads.
        for (key, label, help, values) in [
            ("RemasteredLighting", "Remastered Lighting", "Every wall and floor lit per pixel by the lamps that reach it, with real falloff and shape, and the original's shadows kept. Needed for Relief Maps and Material Highlights. (The map is loaded again.)", vec!["Off", "On"]),
            ("ReliefMaps", "Relief Maps", "With Remastered Lighting: bricks, planks, tiles and grates catch the light with normal maps - the Parallax Occlusion addon's where it has them (shipped with the game), the rest made from each texture. Parallax adds depth to them as you move. (The map is loaded again.)", vec!["Off", "Normal Maps", "Normal + Parallax"]),
            ("MaterialSpecular", "Material Highlights", "With Remastered Lighting: metal, glass, tiles and polished floors shine where the light catches them. (The map is loaded again.)", vec!["Off", "On"]),
            ("EmissiveSurfaces", "Glowing Surfaces", "Light fittings, screens and signs glow past white (with Bloom, a soft halo) and cast their own colour on the walls, floors and people around them. (The map is loaded again.)", vec!["Off", "On"]),
            ("BounceLight", "Bounce Light", "Light bounces once off walls and floors and takes their colour with it: a red-lit wall reddens the floor in front of it, a sunlit floor lifts the room around it, and people pick up the same light. Worked out the first time a map is loaded, which takes longer then, and remembered, free while playing. (The map is loaded again.)", vec!["Off", "On", "Strong"]),
            ("FineShadows", "Fine Shadows", "With Remastered Lighting: the shadows of the level's own lamps are worked out again, four times finer than the original's - crisp where something stands, softer further away. Worked out when a map is first loaded (a few seconds, then remembered), nearly free while playing. (The map is loaded again.)", vec!["Off", "On"]),
            ("LivingInteriors", "Living Interiors", "Screens and televisions throw a light on the room that moves with the picture, and dust drifts in lit air and in the flashlight's beam. For looks only: guards see you no better or worse.", vec!["Off", "On"]),
            ("StreetDetail", "Street Detail", "In the streets of New York, Hong Kong and Paris: downpipes and gutters on brick houses, stone cornices, curbstones along raised sidewalks, and a few cables that sway overhead (more in Hong Kong). Scenery only: nothing to climb, bump into or hide behind. (The map is loaded again.)", vec!["Off", "On"]),
            ("HarbourLife", "Harbor Life", "With Modern Water or the open sea: flashing buoys, patrol boats, ferries, a tug with its barge, a dredger and a freighter with wakes and lights, a distant helicopter, and searchlights over Liberty Island. Scenery only: nothing out there sees you.", vec!["Off", "On"]),
            ("StatueLight", "Floodlit Statue", "The Statue of Liberty as weathered copper in floodlight, with shadows in its folds, rounder edges and lamps shining up the pedestal; the original draws it flat and full bright. The damage stays. (The map is loaded again.)", vec!["Off", "On"]),
            ("LitWindows", "Lit Windows", "About one window in six has a light on behind it: a room you can see into at an angle, curtains, blinds, now and then only a television. Their light falls on the wall and the street below. (The map is loaded again.)", vec!["Off", "On"]),
            ("Weathering", "Weathered Surfaces", "With Remastered Lighting: dirt gathers along the foot of walls and in corners, long walls lose their wallpaper look, and stone, brick and wood show fine grain when you stand close. Streets are grimier than offices. (The map is loaded again.)", vec!["Off", "On"]),
            ("WetGround", "Wet Ground", "With Remastered Lighting: in the rain, stone and brick darken as they soak, the ground catches a dull shine from the lamps, and a downpour leaves a few shallow puddles. Only where rain can reach: under a roof it stays dry. It dries again once the rain has passed. (The map is loaded again.)", vec!["Off", "On"]),
            ("Reflections", "Reflections", "Polished floors, tiles, metal and wet ground reflect the room and the people in it (screen-space: what's on screen). Subtle keeps them faint and blurred; Glossy makes smooth floors shine like they were just mopped. Water and mirrors keep their own reflections. (The map is loaded again.)", vec!["Off", "Subtle", "Glossy"]),
            ("FilmLook", "Film Look", "The picture graded like film: the darkest tones settle to black, shadows lean to a cool night and lamplight to amber, and the corners fall off a little. Kept gentle: what you could make out in the dark before, you still can. The HUD keeps its colors.", vec!["Off", "On"]),
            ("ContactShadows", "Contact Shadows", "With Remastered Lighting: people's feet, ledges, steps and pipes throw a small shadow where they meet the floor or wall, away from the lamps.", vec!["Off", "On"]),
            ("Tonemapping", "Tonemapping", "How light brighter than white is shown. None: the original's look, bright light clips flat. Filmic: highlights roll off smoothly and glowing signs, lamps and bloom keep their colour. AgX: the same with less colour shift in strongly coloured light.", vec!["None", "Filmic", "AgX"]),
            ("EyeAdaptation", "Eye Adaptation", "Your eyes adjust to the light: stepping from a bright room into the dark, the picture opens up over a few seconds; walking into bright light it closes down quickly. Kept gentle, so the night stays dark.", vec!["Off", "On"]),
        ] {
            let mut c = debug_mode_choice();
            c.key = key.into();
            c.label = label.into();
            c.help = help.into();
            c.kind = ChoiceKind::Enum(values.iter().map(|v| v.to_string()).collect());
            c.value = crate::settings::get(key);
            c.saved = c.value;
            items.push(tag(c, "Visuals"));
        }
    }
    /// The accessibility options of our own (access.rs), shown on their own screen.
    pub(super) fn access_items(items: &mut Vec<Choice>) {
        for (key, label, help, values) in [
            ("ReadingSize", "Reading Size", "The size of datacubes, books, messages and object names, as far as they fit. HUD Scale enlarges menus too.", &["Normal", "Large", "Very Large"][..]),
            ("ReadAloud", "Read Aloud", "Your system's voice reads the menus, computers and inventory; with In Game also what you look at, messages, datacubes and choices. The Read Aloud key (\\ unless changed) reads the whole screen, or your health in play. Linux needs speech-dispatcher or eSpeak.", &["Off", "Menus", "Menus and In Game"][..]),
            ("ReadAloudSpeed", "Read Aloud Speed", "How fast the voice speaks.", &["Slow", "Normal", "Fast", "Very Fast"][..]),
            ("SubtitleSize", "Subtitle Size", "The size of conversation, overheard and infolink text, and of sound captions.", &["Normal", "Large", "Very Large"][..]),
            ("SubtitleBacking", "Subtitle Backing", "A dark box behind infolinks, overheard lines and first-person conversations, so the text stands out from the scene.", &["Off", "Dim", "Dark"][..]),
            ("ColorBlind", "Color-Blind Mode", "Friend and foe, health and meters in blue and orange instead of green and red, and the picture's colors shifted so what your eyes miss still shows.", &["Off", "Red-Blind", "Green-Blind", "Blue-Blind"][..]),
            ("PeopleMarkers", "People Markers", "A shape over everyone in sight: a diamond for people who would attack you, a ring for everyone else.", &["Off", "On", "Large"][..]),
            ("ItemMarkers", "Item Markers", "A pointer over things nearby that you can pick up, while they're in sight.", &["Off", "On", "Large"][..]),
            ("CrosshairSize", "Crosshair Size", "How big the crosshair is drawn.", &["Normal", "Large", "Very Large", "Huge"][..]),
            ("CrosshairColor", "Crosshair Color", "The crosshair's color when it isn't on someone (then it shows friend or foe).", &["White", "Yellow", "Cyan", "Magenta", "Green"][..]),
            ("SoundCaptions", "Sound Captions", "Writes down what can be heard - gunfire, alarms, footsteps, doors, animals - with an arrow to the side it comes from.", &["Off", "On"][..]),
            ("MonoSound", "Mono Sound", "Both ears hear everything, for hearing on one side or a single earphone. Sound Captions still show the side.", &["Off", "On"][..]),
            ("ScreenFlashes", "Screen Flashes", "How strongly the screen flashes when you're hit, gassed or near an explosion.", &["Full", "Reduced", "Off"][..]),
            ("NoStrobeLights", "Flickering Lights", "Steady: flickering and blinking lights and alarms burn evenly, for photosensitive players.", &["Original", "Steady"][..]),
            ("CameraShake", "Camera Shake", "How much hits, explosions and heavy landings shake the view.", &["Full", "Reduced", "Off"][..]),
            ("ScreenDistortion", "Screen Distortion", "The swaying, narrowing view when you're drunk, drugged or poisoned. The harm itself stays.", &["Full", "Reduced", "Off"][..]),
            ("ToggleLean", "Lean", "Toggle: press once to lean and again to stand straight, instead of holding the key. Walking off ends it.", &["Hold", "Toggle"][..]),
            ("ToggleWalk", "Walk / Run Key", "Toggle: press once to change between walking and running, instead of holding the key.", &["Hold", "Toggle"][..]),
            ("OneHanded", "One-Handed Layout", "Everything with the mouse alone, one side of the keyboard or half a controller.", &["Off", "Mouse Only", "Left Keyboard", "Right Keyboard", "Left Controller", "Right Controller"][..]),
            ("ToggleAim", "Aim", "Toggle: with Modern Aiming, press the scope key once to bring the sights up and again to lower them, instead of holding it. Scopes always work that way.", &["Hold", "Toggle"][..]),
            ("ToggleFire", "Fire", "Toggle: with a gun in your hands, press once to keep firing and again to stop, instead of holding the button.", &["Hold", "Toggle"][..]),
            ("PadSwapSticks", "Swap Sticks", "The controller's right stick moves and the left one looks.", &["Off", "On"][..]),
            ("GameSpeed", "Game Speed", "Slows the world down to give you more time to see, aim and react. Conversations and your own turning keep their speed. Single player only.", &["100%", "90%", "80%", "70%", "60%", "50%"][..]),
            ("DamageTaken", "Damage Taken", "How much of any harm reaches you, on top of the difficulty you play at. Single player only.", &["100%", "75%", "50%", "25%", "None"][..]),
            ("HackTime", "Hacking Time", "How long you have at a hacked computer before you're traced. Single player only.", &["Normal", "Twice", "Four Times", "No Limit"][..]),
            ("ReadTime", "Reading Time", "Infolinks, overheard lines and lines without a voice stay up longer.", &["Normal", "Longer", "Longest"][..]),
            ("ConversationWait", "Conversations Wait For You", "In face-to-face conversations each line stays until you click or press Space, instead of going on when its voice ends.", &["Off", "On"][..]),
        ] {
            let mut c = debug_mode_choice();
            c.key = key.into();
            c.label = label.into();
            c.help = help.into();
            c.kind = ChoiceKind::Enum(values.iter().map(|v| v.to_string()).collect());
            c.value = crate::settings::get(key);
            c.saved = c.value;
            items.push(tag(c, "Accessibility"));
        }
        let mut c = debug_mode_choice();
        c.key = "KeyBindings".into();
        c.label = "Keyboard / Mouse Bindings".into();
        c.help = "Put any action on any key or mouse button.".into();
        c.kind = ChoiceKind::Action { action: 1, invoke: "MenuScreenCustomizeKeys".into() };
        items.push(tag(c, "Accessibility"));
    }
    /// The Accessibility screen: `all` (every option there is) sorted into its groups, the rest left out.
    pub(super) fn into_accessibility(mut self) -> Enhance {
        let mut items = Vec::new();
        for (group, keys) in ACCESSIBILITY {
            for k in keys {
                if let Some(i) = self.items.iter().position(|c| c.key == *k) {
                    let mut c = self.items.swap_remove(i);
                    c.label = format!("{group}: {}", split_group(&c.label).1);
                    items.push(c);
                }
            }
        }
        self.items = items;
        self.master = false;
        self.sel = Some(Row::Group(0));
        self
    }
    /// Touch controls and gyro aiming (Android).
    pub(super) fn touch_items(items: &mut Vec<Choice>) {
        for (key, label, help, values) in [
            ("TouchLookSpeed", "Touch Look Speed", "How far the view turns for a drag on the right half of the screen.", vec!["1", "2", "3", "4", "5 (Normal)", "6", "7", "8", "9", "10"]),
            ("TouchLookVertical", "Up / Down Look Speed", "How fast the view tilts up and down, against the turn left and right.", vec!["50%", "75%", "100%", "125%", "150%"]),
            ("TouchInvertY", "Invert Touch Look", "Dragging up looks down (touch only; the mouse has its own switch).", vec!["Off", "On"]),
            ("TouchFire", "Fire With", "Fire buttons for either thumb (dragging from the right one aims while it fires), or tapping / holding still on the look side.", vec!["Both Buttons", "Left Button", "Right Button", "Tap Screen", "Buttons + Tap"]),
            ("TouchSize", "Touch Button Size", "The size of the on-screen buttons.", vec!["Small", "Normal", "Large"]),
            ("TouchOpacity", "Touch Button Opacity", "How solid the on-screen buttons and the move stick are drawn.", vec!["25%", "50%", "70%", "90%"]),
            ("TouchVibrate", "Vibrate On Button Press", "A short buzz when a finger lands on an on-screen button.", vec!["Off", "On"]),
            ("GyroAim", "Gyro Aim", "Tilt the phone to fine-tune your aim; dragging still turns the view.", vec!["Off", "On"]),
            ("GyroSensitivity", "Gyro Speed", "How far the view turns for a tilt of the phone.", vec!["Slowest", "Slow", "Normal", "Fast", "Fastest"]),
        ] {
            let mut c = debug_mode_choice();
            c.key = key.into();
            c.label = label.into();
            c.help = help.into();
            c.kind = ChoiceKind::Enum(values.iter().map(|v| v.to_string()).collect());
            c.value = crate::settings::get(key);
            c.saved = c.value;
            items.push(tag(c, "Touch"));
        }
    }
    /// HUD parts (hidden / size / opacity), Smooth Lip Sync, and Debug Mode last.
    pub(super) fn hud_items(items: &mut Vec<Choice>) {
        // HUD customisation: each part shown or hidden, sized, faded.
        for (key, name) in crate::classic_hud::HUD_PARTS {
            let mut c = debug_mode_choice();
            c.key = format!("HUD_{key}_Hide");
            c.label = format!("{name}: Hidden");
            c.help = format!("Hide the {} on the HUD.", name.to_ascii_lowercase());
            c.value = crate::settings::get(&c.key);
            c.saved = c.value;
            items.push(tag(c, "HUD"));
            let mut c = debug_mode_choice();
            c.key = format!("HUD_{key}_Size");
            c.label = format!("{name}: Size");
            c.help = format!("The {}'s size on screen; it stays in its corner.", name.to_ascii_lowercase());
            c.kind = ChoiceKind::Enum(crate::classic_hud::HUD_SIZES.iter().map(|v| v.0.to_string()).collect());
            c.value = crate::settings::get(&c.key);
            c.saved = c.value;
            items.push(tag(c, "HUD"));
            let mut c = debug_mode_choice();
            c.key = format!("HUD_{key}_Fade");
            c.label = format!("{name}: Opacity");
            c.help = format!("How see-through the {} is.", name.to_ascii_lowercase());
            c.kind = ChoiceKind::Enum(crate::classic_hud::HUD_FADES.iter().map(|v| v.0.to_string()).collect());
            c.value = crate::settings::get(&c.key);
            c.saved = c.value;
            items.push(tag(c, "HUD"));
        }
        let mut lip = debug_mode_choice();
        lip.key = "SmoothLipSync".into();
        lip.label = "Smooth |&Lip Sync".into();
        lip.help = "Mouths blend smoothly between sounds and close gently, and people blink visibly (after Joe Wintergreen's lipsync mod).".into();
        lip.value = setting!("SmoothLipSync");
        lip.saved = lip.value;
        items.push(tag(lip, "Visuals"));
        items.push(tag(debug_mode_choice(), "Developer"));
    }
    /// The items the search keeps (every word in the label or help), in order.
    /// The groups in list order.
    pub(super) fn groups(&self) -> Vec<String> {
        let mut g: Vec<String> = Vec::new();
        for c in &self.items {
            let n = split_group(&c.label).0;
            if !g.iter().any(|x| x == n) {
                g.push(n.to_string());
            }
        }
        g
    }
    /// The rows on show: with a search, every matching item (flat); without, each group's header and the items of
    /// the open groups.
    pub(super) fn shown(&self) -> Vec<Row> {
        let q = self.search.get().to_ascii_lowercase();
        let words: Vec<&str> = q.split_whitespace().collect();
        if !words.is_empty() {
            return (0..self.items.len())
                .filter(|&i| {
                    let c = &self.items[i];
                    let hay = format!("{} {}", c.label, c.help).to_ascii_lowercase();
                    words.iter().all(|w| hay.contains(w))
                })
                .map(Row::Item)
                .collect();
        }
        let mut rows = if self.master { vec![Row::Master] } else { Vec::new() };
        for (gi, g) in self.groups().iter().enumerate() {
            rows.push(Row::Group(gi));
            if self.open.contains(g) {
                rows.extend((0..self.items.len()).filter(|&i| split_group(&self.items[i].label).0 == g).map(Row::Item));
            }
        }
        rows
    }
    pub(super) fn searching(&self) -> bool {
        !self.search.get().trim().is_empty()
    }
    /// The text of a row: (label, value).
    pub(super) fn row_text(&self, r: Row) -> (String, String) {
        match r {
            Row::Master => (format!("CLASSIC / MODERN ({} in game)", crate::keybinds::key_of(crate::keybinds::LOOK_SWITCH)), if self.modern { "Modern".into() } else { "Classic".into() }),
            Row::Group(g) => {
                let name = self.groups().get(g).cloned().unwrap_or_default();
                let n = self.items.iter().filter(|c| split_group(&c.label).0 == name).count();
                let sign = if self.open.contains(&name) { "-" } else { "+" };
                (format!("{sign} {name}"), format!("{n} setting{}", if n == 1 { "" } else { "s" }))
            }
            Row::Item(i) => {
                let c = &self.items[i];
                let l = if self.searching() { c.label.clone() } else { format!("    {}", split_group(&c.label).1) };
                (l, Enhance::value_text(c))
            }
        }
    }
    pub(super) fn value_text(c: &Choice) -> String {
        match &c.kind {
            ChoiceKind::Action { .. } => "...".into(),
            ChoiceKind::Slider { ticks, .. } if c.value_text().contains('.') => format!("{} / {}", c.slider_tick() + 1, ticks),
            _ => c.value_text(),
        }
    }
    /// Change the selected item a step (an action item opens its screen instead).
    pub(super) fn step(&mut self, dir: i32, acts: &mut Vec<Act>) {
        let Some(row) = self.sel else { return };
        let i = match row {
            Row::Master => {
                self.flip_mode();
                return;
            }
            Row::Group(g) => {
                // Enter / click / Right opens a group, Left closes it.
                if let Some(name) = self.groups().get(g).cloned() {
                    if dir < 0 {
                        self.open.remove(&name);
                    } else if !self.open.remove(&name) {
                        self.open.insert(name);
                    }
                }
                return;
            }
            Row::Item(i) => i,
        };
        let c = &mut self.items[i];
        match &c.kind {
            ChoiceKind::Action { invoke, .. } if !invoke.is_empty() => acts.push(Act::Push(invoke.clone())),
            ChoiceKind::Action { .. } => {}
            _ => {
                c.cycle(dir);
                // The original screens' settings that take effect at once (volumes, brightness, themes, the
                // window).
                live_preview(c);
                if let Some(a) = choice_side_effect(c) {
                    acts.push(a);
                }
            }
        }
    }
    /// The Classic / Modern row: every covered row switches (applied with the rest on OK).
    pub(super) fn flip_mode(&mut self) {
        let to_modern = !self.modern;
        let items = &self.items;
        let current = |k: &str| items.iter().find(|c| c.key == k).map_or_else(|| crate::settings::get(k), |c| c.value);
        let (mut vals, memory) = crate::remaster::switch_values(to_modern, current);
        if to_modern && !self.memory.is_empty() {
            // Back to Modern before OK: the values just put away.
            for (k, v) in vals.iter_mut() {
                if let Some(m) = self.memory.iter().find(|m| m.0 == format!("Modern.{k}")) {
                    *v = m.1;
                }
            }
        }
        if !to_modern {
            self.memory = memory;
        }
        for (k, v) in vals {
            if let Some(c) = self.items.iter_mut().find(|c| c.key == k) {
                c.value = v;
            } else {
                // Not in the list (a mod's setting that isn't shown): still switched.
                self.memory.push((k, v));
            }
        }
        self.modern = to_modern;
        self.mode_changed = true;
        crate::sound::play_player(
            if to_modern { "DeusExSounds.Augmentation.CloakUp" } else { "DeusExSounds.Augmentation.CloakDown" },
            0.7,
            0.0,
        );
    }
    /// Move the selection among the shown items, keeping it on screen.
    pub(super) fn move_sel(&mut self, d: i32) {
        let shown = self.shown();
        if shown.is_empty() {
            return;
        }
        let at = self.sel.and_then(|s| shown.iter().position(|&i| i == s)).map_or(0, |p| (p as i32 + d).clamp(0, shown.len() as i32 - 1));
        let at = at.clamp(0, shown.len() as i32 - 1);
        self.sel = Some(shown[at as usize]);
        let y = at * ROW_H;
        if y < self.scroll {
            self.scroll = y;
        } else if y + ROW_H > self.scroll + 268 {
            self.scroll = y + ROW_H - 268;
        }
    }
}

/// Settings > Enhancements: the search field and the grouped list.
pub(super) fn draw_enhance(u: &mut Ui<W>, en: &mut Enhance, cx: i32, cy: i32) {
    header_button(u, W::Header(0), cx + 10, cy + 3, 62, "Search");
    // The field sits over the Customize Keys frame's two header wells: black out the art under it, or the
    // first well's bevelled end shows through midway along the field.
    u.c.fill(cx + 73, cy + 3, 262, 18, Style::Normal, BLACK);
    edit_field(u, W::Edit(2), cx + 75, cy + 3, 257, &mut en.search, true, true);
    let shown = en.shown();
    let rows: Vec<Vec<String>> = shown
        .iter()
        .map(|&r| {
            let (l, v) = en.row_text(r);
            vec![l, v]
        })
        .collect();
    let sel = en.sel.and_then(|s| shown.iter().position(|&i| i == s));
    if rows.is_empty() {
        let f = u.f.small.clone();
        u.c.text(&f, cx + 14, cy + 26, 360, ROW_H, HAlign::Left, VAlign::Center, m_col(8), "Nothing matches the search.");
    }
    list(u, 0, (cx + 11, cy + 23, 369, 268), &[240, 129], &rows, sel, &mut en.scroll, false);
}

#[cfg(test)]
mod access_tests {
    use super::*;

    /// Every option the Accessibility screen names is a real setting, and none of ours is left off it.
    #[test]
    fn the_accessibility_screen_has_every_option() {
        let named: Vec<&str> = ACCESSIBILITY.iter().flat_map(|(_, k)| k.iter().copied()).collect();
        for k in &named {
            let known = crate::settings::DEFAULTS.iter().any(|d| d.0 == *k);
            assert!(known || k.ends_with("Bindings") || k.starts_with("Touch"), "{k} is no setting");
        }
        let mut ours = Vec::new();
        Enhance::access_items(&mut ours);
        for c in &ours {
            assert!(named.contains(&c.key.as_str()), "{} isn't on the Accessibility screen", c.key);
        }
    }
}
