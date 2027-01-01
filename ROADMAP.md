# DX RUST roadmap

DX RUST rebuilds the original Deus Ex (2000) in Rust on the Bevy engine, running on the game's own data files.

| Version | What it is | Status |
| --- | --- | --- |
| **1.0** | The original game, every mission, played 1:1 on Windows, Steam Deck / Linux, macOS and Android | Campaign complete; final fixes from v0.15 testing |
| **2.0** | Modern mode: optional enhancements, each a switch in *Settings > Enhancements* (Tab flips Classic / Modern), and Modern multiplayer | Playable now; polish, performance and multiplayer to finish |
| **3.0** | VR: a native Meta Quest 3 / 3S version and an OpenXR PC VR version | Planned, after 2.0 |

## 1.0: Classic (December 2026)
The whole campaign plays through start to finish in Classic: every mission script, map, set piece and ending, and
every system (AI, combat, stealth, skills, augmentations, inventory, conversations, computers, saves, menus, HUD),
checked against the original scripts. v0.15 goes out for testing; what testers find is fixed, then 1.0 ships.

## 2.0: Modern
About 80 enhancements are in and playable. 2.0 ships when all of these are done:
1. **Polish** (under way): every enhancement played on every map it touches and finished. Interface, computers, scope,
   ragdolls and effects have been rebuilt.
2. **Engine** (done): Bevy 0.20.
3. **Ray-traced lighting**: an opt-in lighting mode for cards with hardware ray tracing; the remastered lightmaps
   stay the default.
4. **Frame budget**: 60 fps with Modern on for a mid-range PC and the Steam Deck, 30 fps for Classic on phones.
5. **Modern multiplayer**: internet playtests, Modern combat in PvP, new modes and maps, bots and balance. Its own
   plan is [MULTIPLAYER_ROADMAP.md](MULTIPLAYER_ROADMAP.md).
6. **Accessibility** (in, being tested): a menu of its own with Read Aloud, text sizes, sound captions and mono sound, color-blind
   options, markers, motion and flash limits, toggles instead of holds, aim assist, game speed and difficulty helps.
   Read Aloud and the one-handed layouts (mouse only, one side of the keyboard, half a controller) are the newest.
7. **A richer world** (in, being tested): the look and life of the places themselves, realistic rather than flashy, with the
   original's models:
   - **Lighting and weather**: finer shadows from the level's own lamps (done), bounced light (done), ground that gets
     wet in the rain (done).
   - **Surfaces, signs and windows**: sharper textures with real grain, deeper brick, grime where walls meet the ground;
     signs and lit windows that throw their light on the street, windows with curtains and depth behind them (done).
   - **Statue and stonework**: finer detail and proper floodlighting on the statue and its base (done).
   - **Harbor life**: searchlights, patrol boats, ferries, tugs and freighters with wakes, buoy lights, distant helicopters
     (done).
   - **Rain on things**: water running off roof edges, drops on the scope and on window glass, JC's coat (done).
   - **Heavier firefights**: gun smoke that hangs in the light, brighter flashes, chips and dust off cover, steam from
     grates (done).
   - **Living interiors**: screens that light the room, drifting dust (done).
   - **Depth from the original textures** (after the mod loader): the original pictures upscaled, with height, parallax and
     shine worked out from them on the player's own computer, so the world has real depth without any texture mod.
   - **Hong Kong and Paris skylines**: neon towers with signs; low rooftops and a landmark (done).
   - **Street detail**: gutters, swaying cables, pipes, ledges and curbs (done).
   - **Film-like finish**: deeper blacks, warm lamps against a cool night, contact shadows (done).
8. **Living interface** (started): depth and movement inside the original's own layouts, frames and colors. An option; the
   original's flat screens stay.
   - **Health and augmentations**: the player himself in the screens' frames, with his wounds and augmentations (in, being
     tested).
   - **Inventory**: items as turning 3D models in their slots (in, being tested).
   - **HUD**: a turning figure in the health display, the held item as a model, the compass as a drum (in, being tested).
9. **Mod loader**: install any classic Deus Ex mod and play it. Modern itself needs no mods (done). Mods may run their own
   code; the base game stays Rust.
   - **Install and report** (in, being tested): any mod's folder or download, with a plain list of what works and what
     doesn't yet. Textures, sounds, models, maps and conversations work.
   - **New items and people** (started): a mod's own classes, treated as the original class they are built on.
   - **Mod scripts** (started): a mod's compiled scripts run in a closed engine, with no access to your files or the
     network and limits on their time. Its missions, triggers and objects run theirs; its people, weapons and items have
     begun to (being tested).
   - **Overhauls** (started): a mod that replaces the game's own code plays as a game of its own, one at a time, with
     its own saves. Only what it changes from the original is run. Its maps, items, people, numbers, difficulty,
     mission scripts, perks and the rules for the weapons in your hands and what they do to people, and how
     enemies fight, hear, search and answer alarms, its options screens and most of what is on them, gear that is
     recharged, a secondary item, and its rules for the player's health, food, wounds, movement and stamina and every perk are in (being tested); its other screens come next.
   - **Mod report** (in, being tested): while a mod is played, DX RUST notes each of its scripts that asks for something it
     can't do yet, fails or runs too long, and the mod's code that never ran, in one plain file. A check goes
     through all of a mod's maps at once and lists what its scripts change that DX RUST goes on without.
   - **Test mods**: The Nameless Mod and GMDX.

## 3.0: VR
A proper VR game rather than a flat game in a headset: full motion controls and VR gameplay throughout, physical
reloading as an option, and Modern enhancements added where they suit VR. Two builds play the same: the native Quest
app (Quest 3 and 3S) and a PC VR build through OpenXR, which also streams to a headset over Virtual Desktop.

## Engine principles
- **Original gameplay:** keep its quirks, but not its engine flaws.
- **Fixed timestep:** simulation runs on a fixed step separate from the frame rate; outcomes match the original at
  any frame rate.
- **Saves:** they store only what changed from a map's starting state, so save, load and save gives no drift.
- **Hub maps:** they keep their state when you come back, and the next map is read ahead near an exit.
- **UI:** it scales to any resolution and stays crisp.
- **No map-specific shared code:** mission specifics live in mission scripts, as in the original.
- **One flag store:** conversations, triggers, mission scripts and saves all share it; flags expire by mission.
- **Checked against the original:** every system is compared with the original UnrealScript behaviour.
