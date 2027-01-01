<p align="center"><img src="assets/dxrust_256.png" width="128" alt="DX RUST icon"></p>

# DX RUST

**The original Deus Ex, rebuilt in Rust on the Bevy engine and played with your own copy of the game. Now with co-op
and deathmatch multiplayer.**

<p align="center"><a href="https://discord.gg/cY9kJ7fETm"><img src="https://img.shields.io/badge/Discord-Join%20the%20DX%20RUST%20community-5865F2?logo=discord&logoColor=white" alt="Join the DX RUST Discord"></a></p>

<p align="center"><a href="https://recomplauncher.com/game/dx-rust"><picture><source media="(prefers-color-scheme: dark)" srcset="https://recomplauncher.com/assets/press/launcher/badge-light.svg"><img alt="Get it on RecompLauncher" src="https://recomplauncher.com/assets/press/launcher/badge-dark.svg" height="48"></picture></a></p>

**[Join the DX RUST Discord](https://discord.gg/cY9kJ7fETm)** to report bugs, suggest enhancements and find
multiplayer matches.

## Status

<p align="center">
<img src="https://img.shields.io/badge/Classic-campaign%20complete-2ea44f?style=for-the-badge" alt="Classic: campaign complete">
<img src="https://img.shields.io/badge/Modern-playable%2C%20in%20polish-d4a017?style=for-the-badge" alt="Modern: playable, in polish">
<img src="https://img.shields.io/badge/Multiplayer-co--op%20%26%20deathmatch-1f6feb?style=for-the-badge" alt="Multiplayer: co-op and deathmatch">
<img src="https://img.shields.io/badge/VR-planned%20(3.0)-6e7681?style=for-the-badge" alt="VR: planned for 3.0">
</p>
<p align="center">
<img src="https://img.shields.io/badge/Windows-0078D6?logo=windows&logoColor=white" alt="Windows">
<img src="https://img.shields.io/badge/Steam%20Deck%20%2F%20Linux-1A9FFF?logo=steamdeck&logoColor=white" alt="Steam Deck / Linux">
<img src="https://img.shields.io/badge/macOS-Apple%20Silicon-000000?logo=apple&logoColor=white" alt="macOS, Apple Silicon">
<img src="https://img.shields.io/badge/Android-3DDC84?logo=android&logoColor=white" alt="Android">
</p>

- **1.0, Classic**: the whole campaign plays through start to finish. Final bug fixing from v0.15 testing, then 1.0.
- **2.0, Modern**: every enhancement is in and playable; polish, performance and Modern multiplayer to finish.
- **3.0, VR**: a native Meta Quest 3 / 3S version and an OpenXR PC VR version, with full motion controls.

DX RUST is a from-scratch reimplementation of *Deus Ex* (Ion Storm, 2000). It reads the maps, textures, sounds,
music, conversations and class defaults straight from your install and plays the whole game the way it shipped:
every mission, all three endings, the AI, stealth, skills, augmentations, computers, saves, and the original menus
and HUD. It runs natively on Windows, Steam Deck / Linux, Apple Silicon Macs and Android, with no old engine
underneath.

![DX RUST: the training course, playing as the female JC from the Lay D Denton Project](docs/screenshot-training.png)

> **You need your own copy of Deus Ex** (Game of the Year Edition from Steam or GOG). No game files are included
> here or in the releases.

## Features
- **The whole game**, faithful by default: the original rules, numbers and quirks, checked against the original
  scripts. Every modern change is an optional switch in *Settings > Enhancements* (one searchable list).

  ![Settings > Enhancements: the Classic / Modern switch and every enhancement in searchable groups](docs/enhancements-menu.png)

- **Multiplayer**:
  - **co-op** for up to 16 players through the story, in one shared world;
  - **Classic deathmatch**: the original multiplayer patch rebuilt (its four game types, rules and screens);
  - **Modern Deathmatch and Team Deathmatch** with characters and unlockable weapon skins;
  - room codes, a public lobby browser, and direct codes that work without any server.
- **Classic / Modern in one key.** Press **Tab** (or the key you give it under *Settings > Keyboard/Mouse*) and the screen wipes between the game as it shipped and a modern
  look with every enhancement on, each individually toggleable (your own mix is remembered).

  ![Pressing Tab on the Liberty Island dock: the screen wipes from Classic to Modern](docs/modern-switch.gif)

- **A modern look**: remastered per-pixel lighting with relief maps, real-time shadows, ambient occlusion, bloom;
  storms that gather and pass with lightning that lands, volumetric clouds, fog and light shafts; a wind-driven sea that
  breaks on walls and posts, with a true view from below; frosted glass, mirrors; grass and grown trees; a dynamic 3D skyline.
- **Modern bodies**: skeletal characters (the Machine God team's rebuilt people) with lip sync and blinks,
  ragdolls, fluid blood, wounds and hurt poses, and JC's own body in mirrors, third person and first person.
- **Modern play**: swaying aim with aim-down-sights, a live-lens rifle scope, third person with cover, mantling,
  sprinting, perks bought with skill points, Smarter AI (guards who fight as a group, and a dark that hides you),
  terminals and keypads used in the world, healing by body part, better audio (occlusion, reverb).
- **Controllers**: full gamepad play with remapping, an aug wheel and button glyphs; DualSense light bar, adaptive
  triggers and HD haptics.
- **Accessibility** (*Settings > Accessibility*): menus and the world read aloud by your system's voice; one-handed
  layouts (mouse only, one side of the keyboard, half a controller); text and crosshair sizes, color-blind options,
  sound captions, markers, flash and motion limits, toggles instead of held keys, game speed and difficulty helps.
- **Mods**: Lay D Denton Project (play as the female JC), HDTP, New Vision, Visible Attachments, Augmentique, Helios
  and Parallax Occlusion Mapping, as many at once as you like.
- **Extras**: 50 achievements, saves per character, FSR 1 upscaling, Discord Rich Presence, and an extensive debug cheat menu.

## Getting started
Download your platform's file from [Releases](../../releases).
Once installed it updates itself: *Settings > Updates* in the game, or *Check for Updates* in the launcher, with a
choice of releases or nightly builds. Your saves, settings and mods stay as they are.

### RecompLauncher
[RecompLauncher](https://recomplauncher.com/game/dx-rust) installs DX RUST, keeps it up to date and starts it:
pick your Deus Ex folder on its setup screen, set the display options on the game's page, press Play. Command line
and shortcuts: `dxview --game "path to Deus Ex"`. Achievements unlock in RecompLauncher too, and
`dxview --prepare --game "path"` checks a Deus Ex folder (exit code 0 = fine, 2 = not Deus Ex, 3 = damaged files).

### Where your files go
Settings (`settings.txt`, `launcher.txt`), saves and the `logs` folder sit beside the game when that folder can be
written to. Otherwise they go to `%LOCALAPPDATA%\DX RUST` on Windows, `~/Library/Application Support/DX RUST` on
macOS (an app bundle always uses this one) and `$XDG_DATA_HOME/dx-rust` (normally `~/.local/share/dx-rust`) on
Linux and the Steam Deck. Put an empty file named `portable.txt` beside the game (on a Mac, beside `DX RUST.app`) to
keep everything next to it, for a USB stick or a second copy. Android uses the app's own storage folder.

### Windows
1. Unzip `dxrust-windows-x64.zip` anywhere and run **dxlauncher.exe**.
2. It finds your Deus Ex folder (or click *Game Folder...*). Choose a display mode and resolution, then **Play**.

### Steam Deck / Linux
1. Install *Deus Ex: Game of the Year Edition* through Steam (you don't have to run it).
2. In Desktop Mode, extract `dxrust-linux-x64.tar.gz` (for example to `~/Games/dxrust`) and run `dxlauncher` once
   to check that it found the game. Steam libraries and SD cards are searched.
3. Add `dxrust.sh` to Steam as a *Non-Steam Game* to play from Game Mode, with Steam Input's *Gamepad* template.

### macOS (Apple Silicon)
1. Unzip `dxrust-macos-arm64.zip` and move *DX RUST* to Applications. The first time, right-click it and choose *Open*
   (or run `xattr -dr com.apple.quarantine "/Applications/DX RUST.app"`).
2. Get the Windows game files (they're the same on every platform) into `~/Games/Deus Ex`:
   - **Steam:** run `open steam://open/console`, type `download_depot 6910 6911`, and leave or move the
     `depot_6911` folder it names (DX RUST finds it).
   - **GOG:** `brew install innoextract`, then `innoextract --gog -d ~/Games/Deus\ Ex setup_deus_ex_goty_*.exe`
     (use the `app` folder if `System` is inside it).
3. Open *DX RUST*; the launcher finds the folder. Choose a resolution and **Play**.

Settings and saves are in `~/Library/Application Support/DX RUST`. Resolutions are in points (Retina draws twice
the pixels each way), so pick a smaller one for Modern if the frame rate is low. Turn on *Use F1, F2, etc. keys as
standard function keys* for the aug keys.

### Android
For 64-bit phones and tablets on Android 10 or newer with Vulkan. Snapdragon (Adreno) phones get the whole game:
Classic and Modern, and mods (*Settings > Mods*; downloads are found in the phone's `Download` folder). Phones with
other GPUs (Arm Mali and the rest) play Classic without mods; Mali GPUs take a simpler drawing path that keeps them
stable.
1. Copy your whole *Deus Ex* folder (with `System`, `Maps`, `Textures`, `Sounds`) to the phone or SD card.
2. Install `dxrust-android-arm64.apk`, start it and allow *All files access*: it searches the phone and starts the game.

**Touch:** the left half is a floating move stick; drag on the right half to look, tap to fire, hold still to keep
firing. Use, Jump, Duck, Reload and Zoom sit above the belt, Lean on the left edge. Tap the HUD: belt slots, aug
icons, the health figure (Health), the compass (Goals), the ammo display (change ammo). In menus a finger is the
mouse (long press = right click, two fingers scroll). *Settings > Enhancements > Touch* has look speed, button size,
opacity and optional gyro aim. Bluetooth and USB controllers work as on the PC. Snapdragon phones join any room;
the others join and host Classic co-op. Saves are in `Android/data/com.dxrust.game/files`.

### Multiplayer
Choose **Multiplayer** on the main menu.
- **Host Room**: Classic or Modern first, then the game mode (co-op or one of that family's deathmatches); public
  or private. You get a short code (`DX12`) and a long code (`ABCDE-FGHIJ-KLMNO`); everyone marks *Ready*, then the
  host presses *Start Game*.
- **Join Room**: type either code and pick or make a multiplayer character. **Lobby Browser** lists public rooms.

**Co-op**: the host plays the story (conversations, scripts and travel follow the host); enemies, doors, computers
and kills are shared; each player keeps their own inventory, skills and augmentations. Fallen players get up near
the host (on Hard and Realistic, without their inventory). Use a medkit on another player to heal them. **Y** chats,
hold **Tab** for the scores. Classic rooms switch your mods off; Modern rooms need the host's mods.

**Classic deathmatch** is the original multiplayer patch: Deathmatch, Basic, Advanced and Custom Team Deathmatch
with the original's numbers, skill buying (**B**), augmentations per kill and death screen, and no mods. Pick your
class in *Player Setup*.

**Modern Deathmatch / Team Deathmatch** (up to 8 v 8) need no mods. Make a *Deathmatch Character* (name, face,
loadouts, calling card); with Augmentique installed it also has outfits, and weapon skins that kills unlock. The host sets the map and the frag and time limits.

What's planned for multiplayer, including the new Modern modes, is in
[MULTIPLAYER_ROADMAP.md](MULTIPLAYER_ROADMAP.md).

**No server needed:** the long code holds the host's address. If the room screen says the router didn't open the
port itself, forward **UDP 27972** to the host (or turn on UPnP). Players on the same network find the host on their
own. -- You can also use Radmin VPN or Hamachi to skip port forwarding, similar to playing Minecraft with friends.

**Running your own lobby server:** `dxlobby` (the `dxlobby` crate) is the lobby with a small control window. For a
server with no graphics stack, build it without the window (`cargo build --release --no-default-features` in
`crates/dxlobby`): it then just runs the lobby (port 27962 TCP and UDP), logging to stderr and `dxlobby.log`.
`dxlobby status`, `rooms`, `reset`, `stop` and `upnp` talk to a running server; `--port`, `--admin-port`, `--log PATH|none`,
`--name` and `--key-file` set it up. Players point the game at it with `LobbyServer=host:port` in `launcher.txt`.

### Mods (optional)
**In the game:** *Settings > Mods* lists the mods DX RUST supports with their authors. *Get It* opens a mod's own
page (ModDB) in your browser; save the download in your Downloads folder and press *Install*. DX RUST unpacks it
itself - `.zip`, `.7z` and `.rar` archives, self-extracting ones, Inno Setup and NSIS installers, Windows cabinets and
the Unreal engine's own `.umod` - into its own Mods folder and switches it on. Nothing of an installer is run for
that, so it works the same on Windows, Linux, a Steam Deck, a Mac and Android. *Turn Off* / *Turn On* and *Remove* work
the same way; the change takes effect when the game restarts.

Other installers can't be read, only run. DX RUST offers to do that if you agree: on Windows directly, elsewhere with
the Proton or Wine it finds (Steam's Proton versions, Wine, or those of Lutris, Heroic and Bottles; on a Steam Deck do
this in Desktop Mode). The installer gets a stand-in for the Deus Ex folder, so your game isn't touched, and what it puts
there becomes the mod.

**In the launcher:** the **Mods** page's *Install Download...* does the same for a file you pick; *Mod Assets
Folder...* takes one folder holding mods you unpacked yourself (or set each mod on its own button; right-click turns
one off).

**Any other mod:** *Settings > Mods > Add Another Mod...* takes any Deus Ex mod's download or folder. Its page says what
works and what doesn't yet, and lists its maps to play. Maps, textures, sounds, models and conversations work, and the
scripts of a mod's own missions, triggers and objects run, in a closed engine that can't reach your files or the network.
Its own people, weapons and items keep their own numbers, names and looks, act like the original they are built on and have
begun to run their scripts (being tested). Overhauls that change the game's
code, such as GMDX: Augmented Edition, play as games of their own with their own saves (*Play It* on their row, or the
launcher's *Game* row). That is early: their maps, items, people, numbers, difficulty, mission scripts, perks, weapon,
damage and firefight rules are used, while the player, some of how enemies move and most screens still follow DX RUST's rules.

With support of their own: [Lay D Denton Project](https://www.moddb.com/mods/the-lay-d-denton-project),
[HDTP](https://www.moddb.com/mods/project-hdtp), [New Vision](https://www.moddb.com/mods/new-vision),
[Augmentique](https://www.moddb.com/mods/augmentique),
[GMDX: Augmented Edition](https://www.moddb.com/mods/give-me-deus-ex-augmented-edition) (for the Augmentique and
Visible Attachments in it), [Helios](https://www.moddb.com/mods/helios-texture-overhaul) and its
[Parallax Occlusion addon](https://www.moddb.com/mods/helios-texture-overhaul/downloads/parallax-occlusion-addon)
(*Half Size-Full Depth*). Lay D Denton: on a new game, every other portrait is the female JC. HDTP, New Vision and
Helios have switches in *Settings > Enhancements > Mods*.

Nothing in your Deus Ex install is changed and no mod files are included: every mod is downloaded by you from its
authors' page. Modern mode needs none of them: mods add models, textures, outfits and the female JC.

### The Nameless Mod
[The Nameless Mod](https://www.moddb.com/mods/the-nameless-mod) (Off Topic Productions) is a whole game made on Deus
Ex. Download it from its page and install it with the mod manager (its installer `.exe` unpacks directly), or point
the launcher at a folder you installed it to (right-click the **Game** row). Then set the launcher's **Game** row to
*Nameless Mod* and press Play. DX RUST reads its maps, characters, conversations and Ogg music from your copy; saves
go to their own `TNMSave` folder. In game, *Settings > Mods* switches between Deus Ex and The Nameless Mod (the game
restarts). 

## Building from source
You need Rust (stable, 1.95 or later) and a C compiler: the Visual Studio C++ build tools on Windows, the Xcode
command line tools (`xcode-select --install`) on macOS. On Linux, also:

    # Debian / Ubuntu
    sudo apt install build-essential pkg-config libwayland-dev wayland-protocols libasound2-dev libudev-dev libxkbcommon-dev
    # Fedora
    sudo dnf install gcc pkgconf-pkg-config wayland-devel wayland-protocols-devel alsa-lib-devel systemd-devel libxkbcommon-devel
    # Arch / SteamOS (desktop)
    sudo pacman -S --needed base-devel pkgconf wayland wayland-protocols alsa-lib systemd-libs libxkbcommon

Then:

    cargo build --release -p dxview                                       # the game
    cargo build --release --manifest-path crates/dxlauncher/Cargo.toml    # the launcher
    target/release/dxview "C:\path\to\Deus Ex"                            # or run the launcher

- **macOS app:** `./BUILD_MAC.sh` makes `dist/DX RUST.app` and `dist/dxrust-macos-arm64.zip` (the first build takes
  10-30 minutes).
- **Linux / Steam Deck archive:** `tools/release/build_linux.sh` (cargo-zigbuild, glibc 2.35). On an Arm64 machine,
  `DXR_ARCH=aarch64 tools/release/build_linux.sh` makes `dxrust-linux-arm64.tar.gz` for Arm Linux boards and
  handhelds (Mali GPUs there take the same simpler drawing path as Mali phones).
- **Android APK:** `tools/release/build_android.sh` (Android SDK + NDK and `cargo-apk`).
- **All releases from Windows:** `BUILD_BUILDER.bat` builds and opens `DXBuilder.exe`, the Release Builder. It
  makes the Windows zip on your PC, the Linux archive in WSL (its Setup tab installs WSL and the tools) or on
  GitHub, and the macOS, Android and Arm Linux builds on GitHub (`.github/workflows/release.yml`, from the code on GitHub, so
  push first). It can then upload them to a draft GitHub release with the changelog's notes. Without the repository
  secrets `ANDROID_KEYSTORE_B64` / `ANDROID_KEYSTORE_PASSWORD`, every APK gets a new key, so installing a newer one
  means uninstalling the old one first.

| Crate | What it does |
| --- | --- |
| `unreal-pkg` | Reads Unreal Engine 1 packages: names, exports, properties, textures, sounds, meshes, class defaults, mod folders |
| `dx-level` | Builds a map: BSP geometry, lightmaps, collision, actors, navigation, conversations |
| `imsim-core` | Engine-neutral rules: movement physics, flags, inventory, skills |
| `imsim-audio` | A software mixer: positional sounds and tracker music with section jumps |
| `imsim-water` | The wind sea behind Modern Water: looping wave maps from a measured spectrum |
| `imsim-net` | Multiplayer: the lobby server, encrypted game links, NAT punching and UPnP |
| `dxview` | The game itself, on Bevy |
| `dxlauncher` | The launcher (egui) |
| `dxlobby` | The lobby server, with a control window (egui) or headless |
| `dxbuilder` | The Release Builder (egui) |
| `dxandroid` | The Android app around `dxview`; `vendor/winit` is winit with an Android controller hook |
| `dxtool` | Command-line package inspector |

[docs/code-map.md](docs/code-map.md) says what is in each folder of the game, and which log to look in when something
goes wrong.

### Checking the AI against the original
The original game's packages carry their UnrealScript source, so nothing needs decompiling: `dxtool extract-src`
writes it out, and `tools/ucaudit/ucaudit.py` lines it up with our Rust AI. Every ported function, state function and
state-code label carries a marker comment (`// uc: ScriptedPawn.Attacking:ContinueFire`), and the tool reports, per
class and state, what is ported, what isn't, and numbers in the original that the port never mentions:

    cargo run --release -p dxtool -- extract-src "C:\path\to\Deus Ex\System" dx_src
    python tools/ucaudit/ucaudit.py dx_src crates/dxview/src,crates/imsim-core/src --out ai_audit.md
    python tools/ucaudit/ucaudit.py dx_src crates/dxview/src --classes ScriptedPawn --state Attacking

The extracted source and the reports stay on your machine (they are the game's own files).

## Reporting a problem
If your frame rate sits at exactly 30, turn off *Vertical Sync* (Settings > Display). On a CPU with many cores, also
try *Settings > Enhancements > Display: CPU Worker Threads*.

Bug reports are very welcome: say which map you were on and what you did. If the game crashed or froze, attach
`crash.log` or `hang.log` (beside the game, or in its data folder). What's planned is in [ROADMAP.md](ROADMAP.md);
multiplayer has its own, [MULTIPLAYER_ROADMAP.md](MULTIPLAYER_ROADMAP.md).

## Legal
- DX RUST is an unofficial fan project, not affiliated with or endorsed by Eidos, Square Enix, Embracer or Ion Storm.
- *Deus Ex* is a trademark of its owners. All game content belongs to them and is read from your own copy at run
  time.
- The Lay D Denton Project is used with its authors' permission. HDTP, New Vision, Visible Attachments, Augmentique,
  Helios, Precipitation, GMDX and The Nameless Mod belong to their authors. No mod's files are redistributed here.
- The rebuilt human bodies, rig and animations in `assets/rig` are the Machine God team's, included with their
  permission (credit them if you reuse them). They contain no Deus Ex data.
- DX RUST's own source code is licensed under the **GNU GPL v3.0 or later** (see [LICENSE](LICENSE)).

## Credits
- Ion Storm Austin, for Deus Ex.
- The Lay D Denton Project team, for the mod and permission to support it.
- The HDTP team, the New Vision team, and the authors of Visible Attachments, Augmentique, Helios, Precipitation and
  GMDX (CyberP, and Sarge and the Augmented Edition team), for their mods; Off Topic Productions, for The Nameless
  Mod.
- The Machine God team, for the rebuilt human bodies, rig and animations behind Skeletal Characters.
- Joe Wintergreen, whose lipsync mod's timings Smooth Lip Sync follows.
- Contributors: JohnUzoka (the Performance settings, Lean Rendering / Lean Updates, the FPS counter, Open Sea and many
  speed-ups, from his Nintendo Switch port) and poltak (macOS support).
- The Bevy, egui, gilrs, hidapi and Avian projects, and the Rust community.
