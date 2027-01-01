# Code map

Where things are. Every file starts with a line or two on what it is for; `// uc:` comments name the original's class,
state or function a piece of code answers for.

## Crates

| Crate | What it holds |
|---|---|
| `unreal-pkg` | Reading the player's own Deus Ex packages: names, objects, textures, meshes, sounds, class defaults, scripts |
| `dx-level` | A map made ready to play: `faces.rs` (what is drawn), `zones.rs` (what each zone does), collision, lightmaps, bounced light, movers, navigation, actors, conversations |
| `imsim-core` | Rules with no engine and no Deus Ex in them: movement, inventory, skills, augmentations, alliances |
| `imsim-audio` | The mixer, tracker music, echo and reverb |
| `imsim-water` | The wind sea behind Modern Water |
| `imsim-body` | Falling bodies: joints, masses, muscles that let go |
| `imsim-plants` | Grown trees and grass |
| `imsim-net` | Lobby protocol and encrypted links between players |
| `dxview` | The game (below) |
| `dxlauncher`, `dxlobby`, `dxbuilder` | The launcher, the lobby server, the release builder |
| `dxandroid` | The Android shell round `dxview` |
| `modkit`, `dxupdate` | Installing mods; looking for updates |
| `uvm` | Runs the compiled scripts of mods in a closed box (the base game never uses it); `modding/scripts.rs` is its only way to the game; `modding/overhaul.rs` says which of an overhaul's changed classes run; `modding/scripts/arms.rs` runs its rules for the weapon in hand, `flesh.rs` for what a hit does, `talents.rs` reads its perks, `wits.rs` asks its functions how a pawn fights, hears, answers alarms and searches, `vitals.rs` keeps the player's body and how he moves by its rules, `options.rs` holds its options screens and what was chosen in them |
| `dxtool` | Command-line look into packages and maps |

`vendor/` holds three patched Bevy / winit crates; each has a `README.DXRUST.md` saying what differs.

## The game: `crates/dxview/src`

`lib.rs` starts everything. The rest is in folders, one subject each. A module is reached by its own name wherever it
sits (`crate::weapons`, not `crate::hero::weapons`), so files can move without breaking anything.

| Folder | What it holds |
|---|---|
| `audio/` (2) | Sound and music. |
| `bodies/` (9) | Bodies: models, skeletons, wounds, blood and ragdolls. |
| `dev/` (5) | Test rigs and aids. |
| `hero/` (22) | The player's side of play: moving, weapons, items, skills and augmentations. |
| `input/` (7) | Keyboard, mouse, controllers and touch. |
| `modding/` (6) | Support for other people's mods, read from the player's own copies. |
| `multi/` (21) | Multiplayer: the link, the rooms, deathmatch and its mechanics. |
| `pawns/` (10) | Everyone and everything that thinks: people, robots, animals. |
| `render/` (44) | What the GPU draws: the level, light, water, sky and effects. |
| `session/` (8) | Starting, saving, travelling, settings, and how the app is put together. |
| `story/` (6) | Conversations, missions and achievements. |
| `system/` (20) | The machine underneath: platforms, memory, threads, logs, crash reports. |
| `tnm/` (33) | The Nameless Mod: its player, pawns, weapons, triggers, menus and games. |
| `ui/` (31) | Screens, menus, the HUD and what draws them. |
| `world/` (29) | The level's working parts: doors, triggers, devices, weather, things that fly and break. |

Larger modules have a folder of the same name beside them: `pawns/ai.rs` holds the types and the main system,
`pawns/ai/attack.rs`, `senses.rs`, `orders.rs` ... the parts. Start with the file, then open the part you need.

## Finding a problem

| File (beside the exe, or in the data folder) | Written when |
|---|---|
| `crash.log` | the game crashed: message, last step, call stack |
| `hang.log` | no frame for 10 seconds: which systems were still running |
| `hitch.log` | a frame took far longer than its neighbours: what took the time (`system/stutter.rs`); every three minutes of play, the spread of the frame times |
| `logs/` | every run: everything the game printed |
