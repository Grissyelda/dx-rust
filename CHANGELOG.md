# Changelog

## Unreleased

- **Any Deus Ex mod** (first step): *Settings > Mods > Add Another Mod...* takes any mod's download or folder. DX RUST looks it
  over and says plainly what works and what doesn't yet, and whether files are missing. New maps, textures, sounds, music,
  models and conversations are used; new kinds of items and people act like the original they are built on. A mod's
  own page lists its maps: *Play* starts a new game there. The scripts of its own missions, triggers and
  objects run, in a closed engine that can reach neither your files nor the network and stops a script that never ends.
  Its people, weapons and items keep their own numbers, names and looks and run their scripts too (being tested):
  what hurts them, what they do when hit or killed, whose side they are on.
- **A report of every mod you play**: `logs/mod-report.txt` in the data folder says what the mod's scripts asked for that
  DX RUST can't do yet, which were stopped, what they looked for and didn't find, and which of the mod's code never ran,
  with who asked and on which map. Send it along with a bug report about a mod. (`DXVIEW_MODREPORT=1` looks closer.)
- **Mod installers, read without running them**: Inno Setup and NSIS installers, `.rar` archives (old and new, split ones
  too), Windows cabinets and the Unreal engine's `.umod` now install straight from *Settings > Mods* or the launcher, on
  every system. A zip with an installer in it, or an installer with an archive in it, works too. What an installer
  only offers as an extra is left out and named. Installers of other kinds can be run instead if you agree: directly on
  Windows, with the Proton or Wine already there on Linux, a Steam Deck or a Mac, always into a stand-in for the Deus Ex
  folder, never into your game.
- **Check all of a mod's maps in one go**: a mod in use has *Check All Its Maps* on its page in *Settings > Mods* (The Nameless Mod:
  *Check Its Maps* on its row). Every map it brings is loaded and played for a few seconds, one after the other, and
  `logs/mod-check.txt` says of each whether it loads and how fast, who is in it, which textures and kinds of things can't be
  found, and which exits lead to maps that aren't there. Esc stops it; nothing is saved.
- **Where a mod and DX RUST go apart**: the check also lists what a mod's scripts change on the things in the world that DX
  RUST goes on with in its own way. The first round of it put these right: GMDX's rain and snow fall where its maps
  place them, as hard as it says (and any other mod's made with Precipitation); its difficulty sets how far cameras and
  turrets see and how much they take; what scripts put in crates, write on datacubes or rename is what you find; and
  scripts know which zone a thing stands in.
- **Overhauls play as games of their own** (early): a mod that changes the game's own code, such as GMDX: Augmented
  Edition, starts from its *Play It* button in *Settings > Mods* or the launcher's *Game* row, from your own copy, with
  its own saves. Its maps, items, people, numbers, looks, difficulty menu, mission scripts and new triggers and objects
  are used. The player, how enemies fight and the screens still follow DX RUST's rules, with the overhaul's numbers;
  those come next. Only what an overhaul changes from the original is run. GMDX's Hardcore keeps its word: no saving
  but at its save points and on coming to a map.
- **More of an overhaul's options work**: the augmentation wheel's (Disable All, a free cursor, remembering the cursor, toggling
  on a click or on closing), whether pickups go on the belt by themselves, skill needed to use a weapon, sounds while
  crouched, the flash of a medkit, credits and given items shown in conversations, conversation colours from the HUD,
  ammo on the right, first-person death, signs at the exits, hurried travel scenes, a sound for each skill level, stomping
  pets and cleaner bots, more sparks, gear that is thrown away when spent, and no cheats.
- The line that says how to go on after dying stays readable when the picture has gone black. Belt slots past the tenth
  can be filled and swapped by hand.
- **An overhaul's weapons follow its own rules** in your hands: aim and what steadies it, recoil, damage and how it drops
  with distance, the spread of shotguns, blows, the time between shots, reloads (one shell at a time, where it has them, and
  the trigger ends them early), its own ammo, and its own weapon mods. Enemies' weapons don't yet.
- **Guards give up again:** one who has lost sight of you for long enough stops chasing and goes looking, in every mode.
  Since early December they kept after you wherever you went.
- **Skeletal Characters:** children are drawn at their own height again (they stood as tall as grown people), and a gun
  stays in the hand of someone whose arm is hurt, who flinches from a hit, or who leans.
- **What a hit does to people, animals and robots follows an overhaul's rules** too: how much each part of the body
  takes, blows from behind, headshots by weapon, helmets, shields, and how long a stun lasts.
- **Enemies under an overhaul fight by its rules** for when to fire (how fast each reacts, snipers taking their time), how
  well they aim at somebody running or jumping, strafing, crouching, leaving their post, giving up and dropping a gun
  from a hurt arm. They pick their weapon by its rules, throw its grenades, keep firing where they lost you, grow wary
  of quiet footsteps, get sharper after an alarm, and search hiding places and doors, lighting dark ones with a flare. Its stealth skill makes the player harder to see. "Smarter AI" steps aside for them.
- **An overhaul's rules for the player's body**: what a hit does to him and what armour, suits and augmentations stop, poison,
  healing, food and drink (with a limit to how much he can hold), GMDX's addictions and wounds, which last until seen to
  and are kept with your saves, and how many skill points count. Its Health screen shows how he is doing, with a
  *Traumas* button for the wounds and the medkits they take.
- **He moves by an overhaul's rules** too: how fast he walks, runs and creeps, his stamina (its bar is on the HUD, it drains
  with running, jumping, climbing and swimming, and out of breath he can only walk), jumps and hard landings, how far
  his footsteps carry, and which ledges he can pull himself up to. DX RUST's own Sprint and Mantling step aside.
- **Ammo has its limits back**: you can carry only as much of each kind as the original allows (150 rounds of 10mm), and are told when
  you have enough. Saves from before keep what they hold. An overhaul's own limits apply under it.
- **Ten more of GMDX's perks work**: Endurance, Filter Upgrade, Socket Jockey, Adrenaline Rush, Chameleon, Security
  Loophole, Lawfare, Nimble, Turret Domination and Mobile Ordnance. Under it, thermoptic camo passes lasers only with Chameleon, as it has it.
- **Worn gear under an overhaul** goes on and off and stays in the inventory with the charge it has left, shown on the belt.
  Drag a bioelectric cell onto it to charge it, or let a repair bot do it. One thing over the body at a time.
- **A secondary item under an overhaul**: set one aside with *Second* on the inventory screen, and the Melee Bash key (F)
  uses it at once: food and flares, or a knife or grenade that is drawn, used and put away again. Its perks Field
  Repair and Inventive work, and it decides how many of a thing make a stack.
- **GMDX's last three perks work.** With *Heavily Tweaked* the GEP gun takes a laser sight and a scope: a rocket follows
  the laser's dot, and one fired through the scope is flown from its own nose by looking (Fire sets it off). With
  *Modder* its hacking programs (Use Virus, Stop Worm) are buttons on the ICE Breaker window; computers and cash machines
  have its security levels. With *Tactical Distraction* an animal that finds a body or meat forgets about you.
- **GMDX's seeded random things** (what enemies carry, rounds in found guns, crate contents, skins of drinks and food)
  are drawn from the playthrough's own seed; they all came out the same. Its changes to who hears which conversation, and
  to helicopters that come and go, work.
- **An overhaul's own options screens** open and keep what you choose (double-click a line to change it): GMDX's gameplay
  and quality-of-life options, its model switches, and the *Modifiers* button on New Game, whose choices stay with that
  playthrough and its saves. Options that nothing in DX RUST looks at yet are greyed and say so.
- **Most of GMDX's options now do what they say**: 109 of its 167 gameplay and quality-of-life options (29 before), and 22 of its
  29 playthrough modifiers. Among them: the coloured borders, counts and titles on what you look at; the 12-slot belt
  (- and = pick its last two), ammo in colours, MAGS, loaded ammo and how you stand on the HUD; hit markers; goals and
  pinned notes on the screen; left click that takes out the tool a lock, device or crate needs; double clicks to put away and
  draw; the ammo key going through grenades and blades; searching a body before lifting it; number pad and Clear /
  Backspace on keypads; codes that only work once found; terminals that shut after too many hacks, cameras and turrets that
  start up again, and cameras that mind bodies. Where one is the same as an Enhancement of ours, GMDX's decides.
- **Augmentation wheel on the keyboard**: hold G, point with the mouse, let go. (A controller has had it on D-pad Up.)
- **An overhaul's leaves, moss, stains and cracks** on the ground are drawn with their own pictures (they were black and
  red squares).
- **An overhaul's perks** are on the Skills screen with its own names, texts, prices and needs. Those that do nothing in
  DX RUST yet say so and aren't sold. A twelfth skill has room on that screen.
- **Things a mod's scripts hand to people** end up in their pockets, to be used or found, not on the floor beside them.
- **Things of a mod's you can walk through** can be used too, when their script has a use for them.
- **Smarter AI, redesigned**: guards fight as a group. The nearer half press while the others hold back and keep the corner
  you went round under fire. Between shots they look for a better spot: a clear shot, their weapon's range, low cover, out
  of your sights, never through a friend. They need a moment to bring the gun back on you, less where they expect you,
  and miss more when you cross their view. When you dig in, a soldier may flush you out with the one grenade he carries,
  picked for the job. How good each is comes from the original's own numbers for him, so a thug, a terrorist, a trooper
  and a commando fight differently, and so do a mod's people. Cameras go by the light on you and are quicker up close.
- **Perks rebalanced**, and *Dragon's Tooth Uses Bioenergy* (2 for a swing, 4 more for a cut), *Weapon Inertia* (a spring that
  swings to rest), *Explosions Break Strong Doors* (a door feels the whole blast) and *Muscle Aug Jumps While Carrying*
  (half of what you can lift) work anew.
- **Diegetic Healing, redone**: hold Alt with a medkit (controller: LT) and JC himself stands before you as a hologram, coat,
  shades and outfit included, breathing, each part of him colored by its health. He opens on the part that is worst
  off and turns a little toward the medkit; a tag shows its health and what the medkit will give. Treating it runs a
  band of light over the part and its color climbs back. The black box is gone. His wounds show where he was hit (bullet
  holes, burns, bruises) and close as the part mends, his heart beats faster the worse he is, and poison, drink and
  fire show on him.
- **3D Screens** (*Enhancements > Interface*, on in Modern): on the *Health* and *Augmentations* screens JC himself stands inside
  the original's frames, lines and labels instead of the flat figure. He breathes and turns toward the cursor, wears his
  health and his wounds, and his augmentations glow in his body where they sit, gold at rest and green at work. The
  medical bot's screens too. In the *Inventory*, items are 3D models in their slots, each standing just as its original
  picture shows it; they sway a little, turn round under the cursor and are carried along when you drag them. (Whatever has
  no model keeps its picture.)
- **3D HUD** (*Enhancements > Interface*, on in Modern): a small figure of JC in the health display, turning as you turn, each
  part colored by its health; the item in hand comes round as a model in its belt slot; the compass is a rounded drum. The
  windows stay the original's. It is drawn on a spare processor thread a few times a second rather than by extra cameras.
- **The city's lights hold still**: the windows of the Modern City flickered and swam as you walked (every pixel of a wall
  took it for a different building). They are now the same windows wherever you stand, and much sharper.
- **Fewer hitches**: the first explosion, bullet hole, ragdoll and menu of a session each cost a long frame while you watched;
  what they need is now read behind the loading screen. Switching Classic / Modern no longer builds the new look's
  skyline, clouds, trees and bodies twice. The *Frame Rate Cap* stands aside where VSync already holds that rate (the two
  drifting against each other dropped a frame now and then) and wastes less processor time waiting.
- **Better stutter reports**: `hitch.log` says for each long frame which part of the frame it was in, how many graphics
  pipelines were built and how long the frames around it were, and every few minutes how the frame times were spread.
- **Crash fixed**: high-resolution textures (Helios and other .dds packs) whose size isn't a multiple of four could stop the
  game while a map loaded, often at the intro.
- **Smaller fixes**: the healing figure and the 3D screens no longer disappear after traveling to another map or loading a
  game (nightlies only); people killed before switching Classic / Modern no longer run in place afterwards; the GEP gun's scorch
  mark lies on the ground instead of hanging in the air where someone stood; dialogue choices wait 0.8 seconds
  instead of 1.5 while you skip; terminals used in the world no longer flash the old full-screen picture first.
- **Modern needs no mods**: *Perks* (small talents bought with skill points on the Skills screen) are built in, with their own
  names, prices and numbers, and are a switch in *Enhancements*; they no longer read anything from GMDX. Perks in old
  saves are kept. Modern Deathmatch no longer needs Augmentique either: without it you play as JC, with it you get
  outfits and weapon skins as before. Mods now only add models, textures, outfits and the female JC.
- **Long sessions stay light**: the engine kept a set of graphics buffers for every camera and shadow light that had ever
  existed, thousands after a few dozen maps. They are let go now, and a run through all the game's maps ends with as few
  as it began with.
- **Saving no longer holds the picture**: saves are written in the background, the load screen remembers what it has read
  instead of reading every save each time it opens, and a save holds the current mission's maps, not every map since the
  start of the game.
- **The Classic / Modern key is easy to change** (#83): *Settings > Keyboard/Mouse* lists *Switch Classic / Modern* beside the
  inventory (it was near the bottom, under a name too long to read). Giving an action a key that is taken now swaps the
  two and says so; before, giving Tab to the inventory quietly put the switch on F1.
- **Modern look, faster**: light shafts and reflections take much less work from the graphics card, with the same
  picture, and walls no longer carry the work of windows, rain or underwater light they don't have.
- **Modern Water, rebuilt**: the sea is now a real wind sea (three sizes of waves made by the same mathematics films
  use), so nothing repeats in sight and the chop catches the light down to the ripples. Water has depth: each color
  fades by how far it goes through, shallows show a bed bent by the waves, crests glow a little with light behind them.
  City lights and lamps draw out into long broken streaks, foam gathers where waves break and laps along walls and
  posts. Water under a roof stays calmer and dry.
- **Waves meet the world**: a crest that runs into a quay, a wall or a post is thrown up - a slap and a few drops in
  the calm, sheets of spray in a storm - with sound. Floating things ride the same waves you see.
- **Under the surface** (Modern Water): going under is seamless, with the waterline crossing the view from the bottom
  up. Below, the water closes in with distance, and overhead is the surface itself from inside: a rippling window to the
  sky and lamps, the deep mirrored round it.
- **Storms, built in**: *Enhancements > Weather* no longer needs a mod. *Dynamic* weather gathers, breaks and passes:
  wind first, then rain, then the thick of it, with the sea rising and falling behind them. Rain, wind and surf have
  sounds of their own.
- **A new city across the water** (3D Skyline: *Modern City*): New York at night in real 3D instead of a stretched photo.
  Towers stand where the original's skyline has them, stepped, spired and crowned, with lit windows, floodlit tops,
  blinking roof lights, glowing terminals and traffic along the shore, smoke-lit sky and searchlights. It sinks into the
  haze when it rains, lights up with the lightning and mirrors in the harbour. *Original Photos* keeps the old one.
- **Hong Kong and Paris have cities of their own** (3D Skyline: *Modern City*): slab towers and tall banks with neon signs
  and lit edges over Wan Chai, dark hills behind; round Paris, mansard roofs and chimneys to the horizon, domes and
  church towers in floodlight, and the iron tower. (Paris and the desert bases no longer get a ring of New York towers:
  the game had taken a picture of clouds for a skyline.)
- **A storm's own sea** (Modern Water): the tallest crests spill over in ragged whitecaps, what they spill trails behind
  them, and in the thick of it threads of old foam are strung out along the wind. Seen from above, waves show their
  moonlit side and silt hangs in slow clouds.
- **Lightning that lands**: forked bolts come down on roofs, high places and open water, light everything round them,
  mirror in the waves, throw sparks or a column of water, leave a scorch, and thunder arrives when it should. They
  don't hurt anyone.
- **Battery Park's harbor** is no longer a black hole in Modern Water, and rain no longer draws dark streaks against
  lit clouds.
- **The black splotch** after blowing someone up in Modern (HDTP's items on) is really gone: its scorch mark was drawn
  32 times too large, over half a street.
- **Steadier frame rate**: Classic after a Classic / Modern switch costs what Classic costs again (it went on doing part
  of Modern's work: ambient occlusion, the depth and normal passes, the bones of people no longer there). Opening a
  menu, a terminal or an InfoLink with HD Interface on no longer stops the game while its art is prepared, and the
  first frame of a map lost an 80 ms job. The game no longer drops to 60 fps the moment its window loses focus (an
  overlay or notification was enough); only after five seconds in the background without input. And guards' guns are
  lit one a frame, not all at once twice a second. Reading ahead the map behind a nearby exit no longer takes every
  processor core (a 0.1 second hitch the first time a map was seen); it keeps to a few low-priority threads.
- **Lit Windows** (*Enhancements*, on in Modern): in New York and Hong Kong about one window in six has a light on: a
  room you see into at an angle, curtains, blinds, now and then only a television. The light falls on the wall and the
  street below.
- **Floodlit Statue** (*Enhancements*, on in Modern): the Statue of Liberty is weathered copper in floodlight, with
  shadows in its folds, and lamps shine up the pedestal. The damage stays, and so does the head in the yard.
- **Harbor Life** (*Enhancements*, on in Modern): flashing buoys, patrol boats with wakes and searchlights, a fast launch with
  a blue light, lit ferries crossing over, a tug hauling a barge of gravel, a dredger at work and a container ship far
  out, each on its own round at its own time, with a horn now and then (*Soundscape*); a distant helicopter, and
  searchlights over Liberty Island. Scenery only: nothing out there sees you.
- In the rain, water drips and runs off the edges of roofs and ledges, and goes on for a while after it stops.
  With *Wet Ground* on, drops gather on the rifle's scope and on window glass that faces the sky, and JC's coat darkens
  a little and carries a few beads.
- **Heavier firefights** (*Enhanced Effects*): gun smoke builds up and hangs in a room, lit by every shot (outdoors the
  wind takes it); guards' guns flash and spit sparks, and the flash reaches further; chips lie about for a while; an
  explosion under a roof shakes dust and grit off the ceiling. Street gratings let off soft, turning clouds of steam.
- **Living Interiors** (*Enhancements*, on in Modern): screens and televisions throw a light on the room that moves with the
  picture, and dust drifts in lit air and in the flashlight's beam. Guards see you no better or worse for it.
- **Street Detail** (*Enhancements*, on in Modern): downpipes and gutters on the brick houses of Hell's Kitchen, stone
  cornices, curbstones along raised sidewalks, and a few cables swaying overhead, more of them in Hong Kong. Lit by the
  same lamps as the walls they hang on. Scenery only: you can't climb or bump into any of it.
- **Film Look** and **Contact Shadows** (*Enhancements*, on in Modern): deeper blacks, a cooler night against warmer lamps,
  corners that fall off a little; and a small shadow where feet, steps and pipes meet the floor or wall. What you could
  make out in the dark, you still can.
- **Modern Glass** frosts most windows again: with compressed textures (nearly every graphics card) it did nothing.
- **Fine Shadows** (*Enhancements*, on in Modern): the shadows of a level's own lamps are worked out again, four times finer
  than the original's: crisp where something stands, softer further away. The first visit to a map takes longer to
  load (from a few seconds to half a minute or so, by map and processor); after that it is remembered.
- **Wet Ground** (*Enhancements*, on in Modern): in the rain, stone and planks darken as they soak and softly give back
  the light of lamps and lit walls, and a downpour leaves a few shallow puddles with rings in them. Under a roof it stays
  dry, and it all dries again after the rain.
- **Weathered Surfaces** (*Enhancements*, on in Modern): dirt gathers along the foot of walls and in corners, long walls lose
  their wallpaper look, and stone, brick and wood show fine grain up close. Streets are grimier than offices.
- **Reflections** on floors now find walls, people and lamps further off; before, most of them went missing.
- **Rain falls again**: in the nightly of 24 December no rain fell and no rain or wind was heard, whatever the Weather setting.
- **Calmer reflections** (Modern Water): lights mirrored in the waves are smooth streaks instead of sparkling grains, the far
  shore's reflection no longer flickers, and it doesn't go out when you look from high up (the top of the statue).
- **No more freeze at a map exit**: walking through an exit while the map behind it was still being read ahead stopped the
  whole game until it was done (up to 19 seconds in a test on a slow processor, the first time a map was seen). The
  loading screen comes up instead.
- **Harder to knock over**: a bad number in a list to be sorted, or one part of the game failing, no longer takes the rest
  down with it. If the game stops drawing for ten seconds it writes `hang.log`, saying what it was doing; please attach
  it to a bug report. Every map of the campaign was loaded one after another in a single run, without a crash.
- **Less work in Modern**: models and surfaces that change are written over in place on the graphics card instead of
  being replaced, and the original's water picture is no longer worked out where Modern Water covers it.
- **Tidier code**: the largest source files are split into focused ones and sorted into folders;
  [docs/code-map.md](docs/code-map.md) says where things are.
- **FPS readouts agree**: the FPS Counter and the Debug Mode readout show the same half-second average, plus *low*: the
  rate of the longest frame in it.
- **Lighter on the graphics card**: Real-Time Shadows and Light Shafts no longer look up lamps' shadows for every pixel
  on screen, only where a lamp reaches, and Night Clouds take fewer samples. The picture is the same.
- **Lighter on the processor**: the parts of a person share one set of bones instead of sending a copy each, big buffer
  uploads no longer force a submission of their own, and nobody is posed again while a menu or message box pauses the
  game (Modern did 60,000 vertices of that every frame).
- **Anti-Aliasing** is now Off / SMAA / 4x MSAA (*Enhancements > Performance*). SMAA is the default: at 1080p, 4x MSAA
  took more of a mid-range card's time than the rest of a Classic frame.
- **HD Interface**: no more black boxes behind small letters, and the small *r* is as sturdy as its neighbours.
- **Much less work for the processor**: in Classic the frame rate is limited by the processor, not the graphics card,
  and most of that was the engine's own bookkeeping. A frame of Liberty Island now takes about a third of the
  processor time it did (measured with the graphics work left out). Parts of the engine the game never used are no longer
  in it, small jobs run in order instead of being handed between threads, the interface is laid out only when something
  in it changes, physics sleeps until a body falls, and the frame's commands and data go to the graphics card in a few
  batches instead of dozens. What's on screen is the same.
- **Bevy 0.20**: the engine underneath moved from Bevy 0.19 to 0.20.1 (with wgpu 30 and Avian 0.8). Real-Time Shadows
  now also come from things that stand still, such as plants and doors, which the old version left out.
- **HD Interface** (Modern; *Enhancements*): menus, the HUD, inventory, computers and conversations are drawn at the
  screen's own resolution, with the small text redrawn from the game's large lettering and the art smoothed instead of
  doubled into blocks. Same layout, colors and themes. The launcher uses it too.
- **Terminals In The World** (Modern): computers, public terminals, security consoles, cash machines and keypads are
  now new models of our own standing in the originals' places, instead of a live screen laid over the old boxes. The
  screen fills its bezel, keypads have their own display and real buttons, and security consoles show a standby screen.
- **Diegetic Scope** (Modern): the zoomed view has a scope of its own (eyecup, turrets, mount, a lit reticle with mil
  dots) instead of a lens squeezed into the rifle's model, so nothing cuts into the picture. It swings up to the eye,
  trails quick turns, and jumps with each shot. Every scoped weapon gets it.
- **Live Reactions** (Modern; needs *Skeletal Characters*): people react to being shot. The living rock, twist and
  buckle where the hit lands. With *Ragdolls* the dying stagger and step for their balance, clutch the wound, throw
  their arms out as they fall and curl up before they go limp. Head shots and knock-outs still drop them at once.
- **Ragdolls** are far less janky: knees and elbows no longer snap round when a body goes limp (they turned about a
  hundred degrees on the first step), raised arms aren't flung away, limbs rest on the body and bodies on each other,
  and an arm that goes through a wall comes back instead of dragging the body along it.
- **Alert markers** over guards are smooth shapes with HD Interface on, like the rest of the HUD.
- **Enhanced Effects** (Modern) redrawn: tapered sparks that cool from white to red and break up where they bounce,
  billowing smoke and dust that fades softly into walls and floors, splinters, stone chips and glass shards, a flash
  where a bullet strikes, and explosions with a fireball that cools into its smoke, a ring of dust along the floor
  and burning debris trailing smoke.
- **Settings that rebuild the map** (textures, lighting, terminals and the like) apply when you close the menu: the map
  is saved, built again and loaded back, instead of waiting for the next one.
- **Accessibility has a menu of its own** (*Settings > Accessibility*, both looks): grouped and searchable like
  Enhancements, with everything that helps in one place, including the options that were spread over other screens.
  - **Read Aloud**: your system's own voice reads the menus, computers, keypads and inventory as you move through them;
    with *In Game* also what you look at, messages, datacubes, lines without a recording and conversation choices. A
    key (`\`, can be changed) reads the whole screen again, or your health and energy in play. It turns itself on where a
    screen reader is running on Windows. Linux needs speech-dispatcher or eSpeak installed.
  - **Seeing and reading**: size of subtitles, datacubes, messages and object names; a dark box behind subtitles;
    color-blind palettes and picture correction; crosshair size and color; markers over people in sight (a diamond for
    foes, a ring for others) and over items nearby.
  - **Hearing**: captions for sounds with the side they come from, and mono sound for one ear.
  - **Motion and flashes**: softer or no screen flashes, camera shake and drunken sway; lights that don't flicker.
  - **One-Handed Layout**: the whole game with the mouse alone, the left or right side of the keyboard, or half a
    controller. Leaning, crouching and aiming stay on from press to press, and an action wheel (hold its button, point,
    let go) has everything there's no key left for. The keys also work the inventory and terminals. Your own bindings are
    kept and come back when it's off.
  - **Controls**: toggles instead of holding for leaning, walking, aiming and firing; controller aim assist; swapped sticks.
  - **Pace and difficulty** (single player): game speed down to half, less damage taken, more time when hacking; longer
    infolinks and overheard lines, and conversations that wait for you.
- *HUD Scale: Large* no longer pushes the belt off a 4:3 screen.
- **Multiplayer**: Killphrases are now on in new rooms, along with Uniforms, Framing, Overwatch and Lockdowns.
- **Skeletal Characters**: men's lips meet along the mouth painted on their faces, instead of just above it. (#77)
- **Updates in the game and the launcher**: *Settings > Updates* (and the launcher's *Check for Updates* row) looks on
  GitHub for a newer build, downloads it, checks it, puts it in and restarts. *Update Channel* picks the releases or the
  nightly builds (made from every change). Saves, settings, key bindings and mods stay as they are; saves are also
  copied to `SaveBackup` first, and an update that fails puts the old files back. A new release is offered once at the
  main menu (*Check On Start*). On Android it opens the APK's download.
- **Touch controls**
  - They show up at once on every map (they were lost on a map change until a hidden button was touched).
  - Fire buttons on both sides; drag from the right one to aim while shooting. *Settings > Touch Controls > Fire*
    chooses left, right, both, or tapping the view as before.
  - *Edit Layout...* moves and resizes every button.
  - *Back* on keypads and every other screen; *Skip* in the intro; the touch stick swims.
  - Saving works while someone talks on the infolink (the infolink plays again on load).
- **Conversations**: replies can't be picked for a moment after they appear (longer if you were skipping), so skipping
  fast no longer picks an answer. A "Skip" hint shows at the start of a conversation. A controller's A / X no longer
  skips twice. (#80)
- **Menus**: a half-scrolled last row no longer runs out of the bottom of a list, and labels and values too long for
  their box are set smaller or cut short instead of running over the art. (#79)
- **Intro**: Bob Page and Walton Simons stand as the map places them in cut scenes, so the camera goes into Page's eye.
- **Ultrawide**: the first start picks a field of view for the screen's shape (90 on 21:9, 115 on 32:9), and cut
  scenes, scopes and the weapon follow it.
- **Flashlight**: no black rectangle in the middle of the beam. (#78)
- **Liberty Island's helicopter** no longer comes back in the sky after loading a save made during or after its flight.
  (#81)
- **LAMs and other items with no ammo name** are picked up by their own name. (#82)
- **Wooden crates** get darker as they're damaged, not lighter.
- **Mirrored and stretched doors** (brushes the map scales or flips) stand where they should: The Nameless Mod's
  elevator doors, and glass and doors in ten of the original's maps.
- **GEP gun gibs**: blowing a guard apart throws far less blood. The burst is half the size and slower, gibs trail
  fewer drops, at most 400 drops fly at once, drops at the eye are left out, the drops are a lighter red (they read
  black at night), and the body's old blood pool is dropped when it's gibbed.
- **NPCs running on the spot**: a guard pushing into a wall or another pawn while barely moving now counts as stuck
  (it gives up the leg and picks another), and its legs go by the ground it really covers. Fleeing and burning
  pawns pick a new spot when they can't reach theirs.
- **Battery Park vent**: opening the floor grate while standing on it no longer lifts you round its hinge into the
  shaft wall. Hatches that tip on a hinge don't carry you, and any ride on a mover now stops at the level's walls.
- **Diegetic keypads**: the number keys (and number pad) type the code, and Tab puts in the code from your notes
  instead of switching Classic / Modern.
- **Ladders (Grab Ladders on)**: the highlight box covers the whole ladder, so it's clear what to use.
- **Combat HUD**: a one-time note the first time you load a map with it on, explaining how it fades.
- **Diegetic scope**: no leftward swing the first time you zoom (a long first frame threw the sway).
- **Stealth pistol down the sights**: centred on the barrel, not the muzzle flash.
- **Local Fog** is out of the Modern preset until it's redone for 2.0 (it laid a white haze over scenes).

## v0.15.0

- **Assault rifle down the sights**: Modern Aiming no longer holds a gun so high that its body fills the middle of
  the screen. Every model (HDTP ones too) is measured, and lowered until nothing near the centre line comes up to the
  middle of the view.
- **Modern performance**: the full-screen MSAA copy between the world and weapon cameras is skipped whenever nothing
  draws in between (it was only skipped under Lean Rendering).
- **Android, phones with HDR Rendering off (every phone by default)**: the world stayed black, "LOADING" stayed up
  and the HUD burned in white. The render-resolution path's upscale camera drew in HDR while the others didn't, so
  the world went into a picture nothing showed and the window was never cleared. It follows HDR now, and a new check
  keeps every window camera in agreement (and says so in startup.log if one wasn't).
- **Android**: the crash report's share sheet and the GPU self-test's game-loop start work (they asked the
  Application, not the Activity). After a crash during start-up the saved shader cache is dropped for one run.
- **Android performance**: no SMAA pass with Anti-Aliasing off (the phones' render-resolution path counted as
  upscaling and forced it on: the costliest GPU pass of a phone frame), no depth prepass for Lean Rendering on
  phones (tile GPUs skip hidden pixels themselves; it drew the level twice), and animated meshes keep a fixed box
  instead of Bevy re-measuring every posed mesh each frame (121 -> 21 meshes a frame on the Island). Measured in
  phone mode: SMAA + prepass + opaque pass 76 ms -> 26 ms on the software GPU.
  Characters posed on the CPU (phones) re-pose by distance: every frame within 10 m, every 2nd / 3rd / 4th frame
  past 10 / 20 / 40 m (mesh uploads 116 -> ~90 a frame on the Island).
- **Android: Dynamic Resolution** (Settings > Enhancements > Display, on by default on phones): below ~28 fps the
  world is drawn a step smaller (down to 1/1.4 of Render Resolution on each side), and grows back above ~40 fps.
- **Less memory while a level loads (every platform)**: the level textures' images are made at the end of the build,
  each texture's loaded copy freed as its image is made, instead of both copies living through the whole build
  (about 285 MB less at the peak on Liberty Island with HD textures; it matters most on 3-4 GB phones).
- **Testing**: `DXVIEW_PHONE=1` runs every phone-only path on a desktop.
- **Repository**: only the build scripts are kept on GitHub; the profiling and test scripts are local tools now.

- **Playtest fixes (2026-12-16)**:
  - Modern water reflections are always planar now. The screen-space option is gone.
  - No more one-frame flash of a face across the screen when a third-person conversation ends (the camera still
    drew JC's body layer for the frame it was back at his eyes).
  - Security terminals that unfold zoom in again like before; computers, ATMs and keypads stay live.
  - Ragdolls put down after posing no longer thrash on the floor: overlaps are pushed apart gently, the body stays
    calm for 1.5 s after you let go, and you can't push a part below the floor.
  - NPCs no longer frob doors that are already moving or that need a key, and a door's cooldown covers every piece
    with its tag: no more open-sound spam at the statue doors.
  - Scope: no Modern Aiming drift on a scoped rifle (the swing to the left that showed the model's seams), and the
    lens waits two frames before it shows.
  - Debug god mode also gives endless sprint stamina.

- **Live terminals (Terminals In The World = Live), after Doom 3's in-world screens**: look at a computer's screen
  from close by and it comes up right there on its monitor, with no Use and no camera move. The crosshair is its
  mouse, Fire clicks, your weapon lowers, and you keep looking and walking around. Look away for a moment or walk off
  and it goes down. Clicking a text field (a login) holds the keys for typing until you're done. Keypads: Use, then
  aim at the buttons and Fire, with the game carrying on round you. The older zoom-in behaviour is the setting's
  Zoom In choice.
- **Fluid Blood: no more black splotches in the sky**: a pool under a body lying on top of a narrow wall spread out
  past the edge, and from below it hung in the air as a big black splat against the sky. Pools and splats now shrink
  to fit the surface they land on (traced round their rim), and blood no longer sticks to the level's invisible
  faces (the sky's backdrop round an outdoor map).
- **Posable Bodies: drag bodies by any part**: with Ragdolls and Posable Bodies on, bodies are dragged instead of
  picked up. Use searches a body as before, then takes hold of whatever part is under the crosshair (wrist, ankle,
  head, collar, hips) and drags it, the body hanging limp and sliding along the floor behind you. You walk slower
  while dragging, the hold can't be hoisted above the waist, the mouse wheel draws it nearer or further, Fire gives
  it a shove and Use lets go. The body keeps the pose it's left in (it used to pull back toward how it fell, and
  jerked while held), and guards now find a dragged body where you left it, so bodies can be hidden.
  A dragged body can be taken hold of again as often as you like: its highlight box and Use now follow where it
  lies (they stayed where the pawn fell, so a body moved a few metres couldn't be grabbed a second time).
- **Mod Assets folder from inside the game**: Settings > Mods has a Mod Assets Folder row. Choose... opens a folder
  browser drawn in the mod list (starting from home, Downloads, phone storage, SD cards, drives or mounted disks), and
  Use This Folder checks the folder holds mods DX RUST knows before setting it. This works on every platform,
  including Android (Snapdragon), Linux, the Steam Deck and macOS, where the Windows launcher isn't available. Scan
  Again re-checks the folder and Forget clears it.
- **Crash reports on every platform**: a crash now always leaves crash.log in the game's data folder, including
  hard crashes that happen outside the game's own code (a graphics driver faulting, an abort), on Windows, Linux,
  Steam Deck, macOS and Android. The log says what kind of crash it was, where, and the last step the game had
  reached (for example which map it was loading). On Android the next launch adds the game's own log lines from
  just before the crash, so a report from a phone shows what led up to it.
  The next start also offers to share the report: on Android through the share sheet (mail, Discord, a file),
  elsewhere by copying it to the clipboard for a GitHub issue. Nothing is sent unless the player chooses to.
- **Graphics choices come from what the GPU offers**: at start the game reads the GPU's features (binding arrays,
  indirect draws, compressed texture formats, limits) and makes every drawing choice from them, instead of from the
  GPU's name. Only known driver faults still go by name, each with its reason. The table and the choices are written
  to the run log and startup.log. Any choice can be switched with a `gpu.txt` file in the data folder (lines like
  `gpu_driven=0`), so a player on an untested phone or PC can work around a driver problem without a new build.
- **Shaders compiled once, not every launch**: the graphics driver's compiled pipelines are now kept on disk between
  runs (Windows, Linux, Steam Deck and Android with Vulkan). After the first time a map or the Classic / Modern switch
  has been seen, later loads skip most of the driver's compile work, which phones felt most as long loading screens.
  A damaged cache file is ignored; `pipeline_cache=0` in gpu.txt turns it off.
- **GPU errors no longer close the game without a word**: Bevy's answer to any graphics error was to quit at once,
  which looked like the game vanishing (the likely cause of phones closing as a map loads). Each error is now written
  to the run log, startup.log and `gpu_errors.log`. The game keeps drawing through validation errors, rebuilds the
  renderer once if the graphics device is lost, and only stops (writing why to crash.log) when it can't go on.
- **GPU self-test**: `dxview --gpu-selftest` (or GPU_SELFTEST.bat) checks, without any game files, that the GPU and
  driver can draw everything the game draws: every material and blend mode, lightmaps, characters skinned and
  vertex-animated, water, mirrors, the HUD, in four set-ups (plain, the Modern effects, 4x MSAA and the simple path
  for phones). It reports failed shaders, GPU errors and objects that didn't draw to `selftest.txt`. On Android it
  runs when Firebase Test Lab starts the app as a game loop, so it can be tried on many real phones.
- **Phones: compressed textures**: phone GPUs can't read the PC's compressed texture format, so every texture went
  to them uncompressed, at eight times the memory. Opaque textures are now compressed to ETC2 (which every Vulkan
  phone reads) as a map loads, cutting texture memory and bandwidth to an eighth. (Liberty Island: 169 textures in
  about half a second on two cores.) See-through textures stay as they were.
- **Phones: memory and heat**: on devices with 4 GB of RAM or less the next map is no longer read ahead and less
  decoded speech is kept. A phone that reports it is running hot (Android's thermal status) holds the frame rate
  at 45, or 30 when severe, until it cools, and the frame cap now sleeps instead of spinning a core on phones.
- **Phones: a Modern tier**: phones that play the Classic look (Mali and other non-Snapdragon GPUs) can now turn on,
  one by one, the 39 Modern enhancements that cost the GPU nothing: Sprint, mantling, ladder grabbing, smarter AI and
  alert markers, modern aiming, melee bash, item rotation and sorting, dialogue hotkeys, codes from notes, the
  optional fixes and the rest of the gameplay and interface ones. Their choices are kept between runs.
- Classic movement checked against the original game, sample by sample, in eight scripted test runs:
  - The player and every NPC now rest on the floor at the same height as in the original. Before, everyone stood
    about 2 units too high.
  - Crouching now lowers you by the same amount as the original, and the view settles at the same height.
  - Jumping into a wall no longer carries you up and over it: gravity keeps pulling at its full rate while you
    slide along the wall.
  - People and robots placed in a level now wait a moment (0.2 to 1.2 seconds) before they start their patrols and
    other orders, as in the original. One you can already see starts at once.
  - People who sit (the bums, the off-duty troops) now start where the level places them and walk over to their
    chair, instead of appearing already seated.
  - People and animals that wander (bums, off-duty troops, rats, cleaner bots) now stay put until you come into
    view, as in the original: out of sight they wait, which is also why some fights only start once you see them.
    Patrols keep walking whether you can see them or not.
  - On the four maps with two player starts (the Area 51 bunker, final area and Page's lab, and the Vandenberg gas
    station) you now begin at the same one as the original.
- A decoration resting on a desk or floor no longer sinks a little each time a save is loaded.
- Thrown bottles (wine, liquor, 40oz) shatter into glass when they hit something hard, as in the original.
- A lit flare that lands in water goes out.
- Cage lights (567 placed across the game) now switch on and off when something triggers them.
- A friend who turned on you and calms down now says so before the fight ends.
- People no longer let a door close on them: one that swings or slides into someone turns back.
- **Cowering civilians** now drop into a crouch, hold it, and every few seconds may scurry a short way to another
  spot before cowering again, instead of freezing on one pose.
- **Karkians and Grays fall their own way** when they die: a Karkian rolls over sideways, a Gray pitches forward
  or back further than a person.
- Anna and the MJ12 commandos no longer use two-handed poses (their meshes don't have them).
- Shields (bosses and commandos taking reduced damage) now flash round them when hit.
- A friend you hurt who turns on you now says so as the fight starts.
- Robots already shut down by EMP are no longer scrambled by a scramble grenade.
- **People told to leave now leave**: pawns with Leaving orders (and ones set to leave after fleeing) disappear
  once nobody has seen them for five seconds, as in the original, instead of patrolling forever.
- Orders a conversation gives someone now wait until the conversation is over before they act on them (cut
  scenes still apply them at once), so nobody walks off mid-sentence.
- People thrown off their feet or dropping from a ledge now hold their falling pose in the air.
- **Women and boys cry out in their own voices** when hurt or killed: civilians and thugs played the male cries
  their class defaults name, as the original overrides those at start.
- Dobermans and mutts bark now and then.
- Agents and augmented bosses who blow themselves up on death now make a noise the whole area hears and leave a
  scorch mark on the floor.
- Two people can share a couch: a seated pawn takes the free seat nearest to where it was placed, instead of
  claiming the whole couch.
- **Blasts knock people back**: rockets and thrown grenades now shove anyone caught in them away from the
  centre and up off their feet, weaker toward the blast's edge (robots stand firm).
- Karkians, Greasels and Grays are no longer stunned by the riot prod or blinded by gas; as in the original they just
  flinch.
- **The shady man in Hell's Kitchen tails you** (Shadowing orders): he keeps 400 to 700 units back, catches up
  (running when far) when you get away or out of sight, and turns to watch you. Before, he just stood still.
- **Grenade dodging** follows the original more closely: people who run from a live grenade check every half
  second, run again if they're still in its blast, and otherwise stop and watch it until it's gone, instead of
  running for a fixed 2.5 seconds.
- **Karkians and Greasels eat bodies** as in the original: when calm they go to a nearby body, settle in and
  chew, spilling blood and healing a little with each bite; a body bitten enough comes apart. Karkians stop now
  and then to look up from the meal.
- **Robots speak**: security and military bots now play their own recorded lines when they spot a target, lose
  it, run dry, are badly damaged or give the all-clear, and beep as they scan on patrol, instead of staying silent.
- **Karkians, Greasels and Grays** now growl, call and cry out (idle, spotting you, badly hurt).
- **Robots hit by EMP** throw sparks while still running, and smoke, zap and fall quiet when they shut down; a
  shut-down robot ignores new orders.
- Robots and animals now flee only on low health and never drop their weapons, as in the original.
- Patrolling guards may now say their "looking around" line when they pause at a patrol point.
- A pawn that falls out of the level dies instead of falling forever.
- **Fixed: the assault rifle's 20mm ammo** - with 20mm loaded it now fires its grenade (one shot a second, two-second
  reload, its own fire sound) as in the original; switching back restores automatic bullets. Before, loading 20mm
  changed nothing about how it fired. The same rule applies to every weapon with a second ammo type.
- **Auto reload** now reloads the moment the shot that empties the clip is fired, as in the original, instead of on
  your next trigger pull, and a gun brought up with an empty clip reloads straight away.
- **Picking darts and throwing knives back up**: a dart or throwing knife stuck in a wall can be frobbed to get it
  back (one dart of that kind, or the knife with one throw), as in the original.
- **Scope after reloading**: a scoped rifle reloaded while zoomed goes back to the scope once the reload is done.
- **Scorch marks**: rockets and other exploding projectiles leave a scorch on the surface they hit, sized by their
  damage, as in the original.

- **Fixed: crash switching from Modern to Classic** in Settings > Enhancements (or with Tab when Reflections or
  Upscaling were on): the reflection and upscaling passes now follow the image format when HDR turns off.
- **Fixed: macOS crash on Play** (GitHub #76): the render schedule keeps Bevy's own executor on macOS, where the
  Metal surface must be set up on the main thread.

Classic parity, physics (read against the original engine's own code; see docs/parity.md):
- **Walking floors are 0.7, not 0.7071**: the engine calls a slope walkable from a normal Z of 0.7 everywhere. A few
  steep ramps that stopped you now let you walk up them, as in the original.
- **Hovering over the floor**: a walking pawn keeps a gap of about 2 units over the floor (1.9 to 2.4, set to 2.1
  when outside it), so eye height and everything standing sits where the original puts it.
- **Velocity**: acceleration and friction follow the original's rule. Letting go of the keys slows you in small
  slices and stops you dead under 10 units/s, and dropping from a run to a walk eases the speed down instead of
  cutting it. Walking holds acceleration to 30% too, so you get up to walking speed more gently.
- **Jump arcs**: falling moves on the midpoint velocity like the original, so jumps reach their full height (about
  1.3 units higher than before) at any frame rate. Air control follows the original's rule at and under 10 units/s.
- **Stairs**: stepping up climbs several steps in one frame when needed, slides along what it can't climb, and slides
  off something too steep to stand on.
- **Swimming**: leaving the water while rising slowly gives the original's little hop out (40 + 0.4 x your speed
  upward), and only near-vertical walls are climbed out of.
- **Falling objects** (crates, barrels, bodies dropped by scripts) fall on the same exact arc as people now, land on
  0.7 slopes, and stop speeding up at the original's terminal velocity.
- **Projectiles underwater** slow down like the original's (darts lose speed in the water).
- **Enemy rate of fire**: an enemy's time between shots grows with how poor a shot it is (the weapon's shot time x
  (2 x the enemy's accuracy rating + 1)), as in the original. Most enemies now fire a little more slowly than before;
  sharpshooters are unchanged.
- **Guns underwater**: the pistol, flamethrower, GEP gun and plasma rifle only work in air, as in the original: under
  water they click dry. The assault rifle, crossbow and melee weapons still work.
- **Long shots**: past a gun's accurate range the original lowers the hit point a little (its stand-in for bullet
  drop), which changes which body part a long shot hits. Your shots now do the same.
- **Dancers dance**: people placed with the Dancing order (the Hong Kong clubs and others, 25 in all) play their dance
  loop and now and then turn on the spot, instead of standing still.
- **Placed orders**: people a map starts out Attacking, Running To, Going To, Waiting For, Following, Alerting or
  Seeking now carry those orders out from the start (they used to stand until something set their orders again).
- **Enemies take fall damage**: a hard landing hurts an enemy's legs and body by the same rule as yours.
- **Guards notice your flashlight**: a guard looking for you that is inside the flashlight's light, or faces it with
  a clear line, goes to look where you are (checked once a second), as in the original.
- **Choosing who to fight**: in a fight, enemies weigh up their targets every 5 seconds and when they lose sight of
  one: whoever is sounding an alarm, attacking them or armed comes first, then whoever is nearest. An enemy that
  loses you now turns on another foe in plain view before going to search.
- **Enemy grenade throws** follow the original's check: an enemy works out the flat and the lobbed arc that reach
  your feet (or a spot beside you), follows each one's bounces, and throws only along one that comes to rest near
  you and not at its own feet. Before, a thrown grenade flew straight at the floor spot.
- **Sideways sprints** in a fight now pick their direction like the original: a quarter turn from the enemy, with a
  random swing that mostly stays close to it.
- **Spawned creatures** (rats and other generator spawns) face round the generator's own heading by its Focus
  setting, as in the original.
- **Falling enemies don't steer**: a pawn in the air follows its momentum until it lands, then carries on.
- **People walk round each other**: an NPC that walks into you, another person or a decoration now steps round
  it on the side away from it, as in the original, instead of standing stuck until it re-plans its route. Two NPCs
  going round each other pick the same side.
- **Running from grenades**: a person getting away from a live grenade now runs to the nearby path point that leads
  most directly away from every danger in range (leaning the way it was already running), as in the original,
  instead of a straight line away from one grenade.
- **Wandering** follows the original: a wandering character walks back home first if it has one and strayed, then
  heads for a random reachable spot a few hundred units away (leaning toward home), pauses about six seconds (less
  if restless) and picks again. It used to hop between path points near home with shorter pauses.
- **Conversations**: a seated character turns toward whoever is talking only as far as its seat allows (about 30
  degrees either way) instead of swinging its whole body round; a character told to follow you, run to you or wait
  for you stands still once a cut-scene conversation starts, as in the original.
- **Objects landing on an edge**: a crate or other decoration that lands balanced on a ledge with nothing under its
  middle now hops back onto the supported side (up to five times) instead of resting half in the air.
- **Sitting back down**: a character whose orders are to sit, but who is on its feet (disturbed, or never got to
  its seat), now walks back to the front of its seat - round to the front if it comes from behind - and sits again,
  as in the original. It used to stay standing wherever it ended up.
- **Conversations**: other characters ignore someone while they're in a conversation (they won't pick them as a
  target until it ends), as in the original.
- **Falling bodies slide with the fall**: a person killed falls forward or back and their body slides a short way
  that direction while the death animation plays, as in the original, instead of staying on the exact spot.
- **Landing on someone's head**: jumping or dropping onto a character now throws you off with a small hop, as in
  the original, and a hard enough drop hurts them ('stomped' damage to the head) - unless they're a person who
  isn't hostile to you. A swimming character is shoved instead.
- Parity tools: a ledger of every original native and physics function with its status in our code, and a trace
  mod for the original plus a matching tracer in our build (DXVIEW_TRACE) to compare the two run for run.

Lighting and water, without ray tracing (all in the Modern mix; each its own switch in Settings > Enhancements):
- **Bounce Light** (Off / On / Strong): light now bounces once off walls and floors and carries their colour, so a
  red-lit wall tints the floor in front of it and a lit floor brightens the room around it. People and objects get
  the same light from probes placed over the floors and along the paths. It's worked out the first time a map
  loads (a few seconds), saved, and costs nothing while you play.
- **Reflections** (Off / Subtle / Glossy): polished floors, tiles, metal and wet ground reflect the room and the
  people in it. These are screen-space reflections on the world's own surfaces; water and mirrors keep their own.
- **Tonemapping** (None / Filmic / AgX): light brighter than white rolls off smoothly instead of clipping, so
  glowing signs, lamps and bloom keep their colour.
- **Eye Adaptation**: the picture slowly opens up in the dark and quickly closes down in bright light. It's kept
  gentle so the night stays dark.
Gore (all in the Modern mix; Low Gore turns it off):
- **Wounds On Bodies, rebuilt**: wounds are now drawn on the skin itself, exactly where a shot went in (and, for
  heavy rounds, where it came out): a dark opening, torn flesh, a stain soaking out and blood running down in
  rivulets that lengthen and stay glossy while wet. They can't float off the body any more and stay put in any pose,
  ragdolls included. Burns char the skin, blows leave bruises, and the dead bleed harder for a while.
- **Dismemberment** (new): a heavy enough killing shot takes off what it hit. A head can be blown apart or knocked
  clean off, and arms and legs come off at the shoulder, elbow, hip or knee (shotgun pellets count together). The part
  tumbles off trailing blood and slaps down in a splat, and the stump pumps blood with a slowing heartbeat.
- **Fluid Blood, louder**: more droplets per hit, a red mist puff, back-spatter that splashes the wall behind
  someone shot through (with runs down it), meaty chunks that arc and leave trails, and fast drops that splash on.
- **Modern Water**: lamps around the water now glint on the waves, and the floors and walls under water sheets
  shimmer with moving caustics.
- **Augmentique 1.0** (the stand-alone release, not the one inside GMDX): JC no longer appears as a floating head
  over a pair of trousers. That release lists its outfit groups in a shorter form, which was read with men and women
  swapped, so male JC was given the women's coat model dressed in his own textures (GitHub #71).
The Nameless Mod (reported with a video, thank you):
- **Doors closing on you now bounce back**: many of its doors (and lifts) are set to reverse when they run into
  someone, and they went straight through the player, people and furniture instead. Every mover now does what the
  original does when it runs into something: it stops, goes back, crushes or carries on, as the map asks, and
  furniture in its way takes the hit. Deus Ex's own doors are nearly all "carry on", so they behave as before.
- **Cars are painted again**: its cars carry their paint jobs inside the mod's own packages, which weren't looked in,
  so they drew as plain white shapes.
- **In-game main menu**: with older releases of the mod (2.0) the menu in a game came up as a bare title bar with
  no buttons. It now falls back to the title-screen menu (and then Deus Ex's own) when a menu has no buttons.
- **Intro**: a line waiting for its recording to finish decoding now holds the cut-scene cameras too, so on slower
  devices the cameras no longer run ahead of the conversation.
Posable Bodies (Modern):
- **No more flying bodies**: a body you'd posed or dropped could thrash about for ever, and one held just off the
  floor jerked and flew. Ragdolls were treated as if every person nearby, their own body included, were a solid
  pillar; bodies now only collide with the level and furniture. The hand also holds a limb on a firm spring (it
  can't fight the floor with unlimited force), moves with the physics instead of once a frame, and a held body is
  damped and kept from flying apart.
- **Use a moved body again**: Use now aims at where a ragdoll lies, not where the person first fell, so a body you
  posed somewhere else can still be searched, picked up or posed again.
Android (and The Nameless Mod on phones):
- **Too bright with Lean Rendering** (on by default on phones): rooms lit by many lamps that switch on and off (The
  Nameless Mod's light switches) went almost white, which also hid the translucent menus and the object belt
  against it - the "empty" in-game menu and the lone fist icon. Each moving or switchable light now adds its light
  the way the PC look does.
- **Taps**: a quick tap that started and ended between two frames was lost; menus took the pointer from the last tap
  only, so on the desktop touch test every later tap landed where the first one was.
- **Intro**: cut-scene cameras no longer fall behind the speech on slow phones; a line now waits (up to 2.5 s) for
  its recording to finish decoding, so voice, subtitles and lips start together; a cut-scene line without a recording
  moves on by itself; taps to move the intro on no longer raise Trestkon's fists or press the hidden Crouch button
  (you arrived crouched); a crouch toggled on a phone ends with the map.
- **Touch Controls** (Settings > Touch Controls, phones only): Touch Look Speed in ten steps, Up / Down Look Speed,
  Invert Touch Look, Tap / Hold To Fire on or off, button size and opacity, vibration, Gyro Aim and its speed. Saved
  with the other settings.
- **Mali**: 8 GPU lights instead of 24 for flashes and lamps, and 4x MSAA off by default.

## v0.14.1 (Android)

- **Render Resolution** (Settings > Display on phones) replaces Screen Resolution and Display Mode there, which
  couldn't change anything (a phone's window is always the whole screen): the world is drawn at 100 / 67 / 59 / 50 /
  33% of the screen's size and stretched, while the weapon, HUD and menus stay sharp. Mali phones start at 67%.
  Upscaling's TAA and FSR passes are no longer used on phones (they cost a small GPU more than they saved: a Mali-G57
  went from 30 to 15 fps with Performance on).
- Touch buttons no longer stay hidden at start on phones that report a built-in key as a game controller: a finger
  now counts as the input in use, and the overlay only fades while a controller is really being played with.
- Snapdragon phones: The Nameless Mod can be started (Settings > Mods > Play It) - the app restarts into it instead
  of closing, and the mod is picked up at start-up.

## v0.14.0

The highlights since v0.13.1 (the detailed notes for each day follow):
- **The Nameless Mod**: play the whole mod in DX RUST from your own install (the launcher's Game row, or Settings >
  Mods). Its missions, conversations and ogg soundtrack, Trestkon's fists and augmentations, legendary weapons,
  difficulty levels with Nightmare respawns, the terminal games (Pong, Breakout, Tetris, the packet puzzle, text
  adventures, the idle clicker, IRC and the in-game web), its own menus, cheats, music player, notes screens and
  achievements.
- **Modern multiplayer mechanics** (deathmatch): a living level with guards and heat, loadouts and progression,
  downed / revive / interrogation, light and sound as cover, name-tag colours and calling cards, and five new room
  switches: uniforms, the overwatch seat, sector lockdowns, framing and killphrases.
- **Mod manager**: install mods straight from their downloads (zip, 7z and installer programs) in Settings > Mods
  or the launcher.
- **Android**: Snapdragon phones get Modern mode, every enhancement and mods; Mali phones take a simpler drawing
  path. **Arm Linux** builds for boards and handhelds.
- **Diegetic terminals** sit exactly on the personal computer's own middle panel.
- Ragdolls with muscle tone, riding movers, swimming fixes, steadier frame times and a much faster Classic / Modern
  switch, controllers through SDL3, RecompLauncher support, run logs and a portable mode.

### Diegetic terminals fitted to the model (November 24)
- The live terminal and the standby screen now sit exactly on the personal computer's own middle panel. The
  model's three panels share their corners, and were joined into one wide flat screen that cut through the two
  angled side panels; they are now told apart by plane. The original holographic side panels stay lit beside the
  working screen, and only glass that would be in front of the picture is hidden while it's in use.

### Android and Arm (November 24)
- Snapdragon (Adreno) phones now get Modern mode, every enhancement and mods (Settings > Mods, the Tab switch,
  Modern multiplayer rooms). Mod downloads are found in the phone's Download folder, and Get It opens the browser.
  Other phones keep the Classic game.
- The GPU is checked before anything else starts, so the look and the mods are decided from it.
- Mali: Immortalis GPUs (Mali's newer name) now take the simple drawing path too, and so do Mali GPUs on Arm Linux
  boards and handhelds (Panfrost / Panthor drivers).
- Arm Linux builds: `DXR_ARCH=aarch64 tools/release/build_linux.sh` makes `dxrust-linux-arm64.tar.gz`, built on
  GitHub's Arm runner by the release workflow (`arm64`) and the Release Builder's new Arm Linux row.
- README: the Classic / Modern switch in motion.

### Menus (November 24)
- Message boxes drawn over another menu (Multiplayer's "could not reach online services", confirmations) get a
  solid dark backing when menus are translucent, so the menu below no longer shows through their text.
- The Multiplayer screen's "Deathmatch Character" button is now "DM Character" (the long label ran past the button).

### Multiplayer: Modern mechanics (November 24)
Five new switches on Match Settings > Mechanics... for Modern rooms (all on but Killphrases):
- Uniforms: Use on a knocked-out guard takes his uniform. The level's staff take you for one of them and rivals see
  a guard. Running, showing a weapon near guards, or a restricted room makes them suspicious, then blows the
  cover. A rival who looks straight at you from close in, or has Vision running, sees who you are. Lasts two and a
  half minutes, four for the Infiltrator.
- Overwatch: every security computer is a seat. Its console shows every camera of the level live (switch them on as
  yours), the turrets, the doors nearby (lock or unlock), and the rivals the cameras see right now: send the guards
  after one. Your body stays in the room: a hit throws you out, and a rival's multitool or an EMP blast cuts the
  seat's power.
- Lockdowns: from a seat, seal a sector. Its doors shut and lock and its gas, steam, fire or electrified water runs
  for half a minute, then a cooldown. A multitool forces a sealed door; a hazmat suit takes most of the hazard.
- Framing: weapons are registered to their owners and a dying player drops his. Guards who find a body blame the
  owner of a gun lying beside it, else whoever did it; a gun lying about on its own makes its owner suspicious.
- Killphrases: every player has a three-word phrase, new each life. Its words hide in datacubes, intercepted
  messages at the security computers and interrogations. Know all three and say them to his face: he dies.
- Silent takedowns: a guard taken down at once, with no other guard or camera watching, raises no alarm.
- Restricted rooms on all five maps (the security rooms): the HUD says when you're in one.
- The counter table: every power has an answer (Vision and goggles see cloaked rivals, an EMP shuts down a hacked
  turret for 20 seconds, and the rest above), kept in the data file.

### The Nameless Mod: its own menus, music player, notes and HUD details (November 24)
- Menus: the mod's main menu (its title, buttons and version line; in a game the first button goes back to the
  title screen), its Settings menu and the screens behind it - Options (with IRC Settings), Display, Sound and
  Controls with the mod's own art and choices (soundtrack, mouse sensitivity in its 0.1-10 steps, item refusal,
  IRC messages), and the TNM Settings, Item Refusal and Cheats lists, each switch with its description. The
  Load and Save screens use the mod's art and wider date column, put the difficulty in front of a new save's
  name and follow the Use EU Timestamps option. Saving is off where the mod forbids it (after certain story
  events, in the stealth course, during an infolink unless Allow Saves During Infolinks is on).
- Cheats: the cheat list runs the mod's cheats - invisibility, god mode, flying and walking, PlayersOnly, the
  upside-down view, nobody seeing you, every pawn hating or loving you, MassBan, firewalls for all, the "bruh"
  sounds, burning or killing what you look at, opening the door you look at, a summoned ghand, all keys, items,
  images, credits and weapons, EquipMe's kit, reset ATMs, shrinking the world, and more. A few that only open
  the original's developer windows say they aren't in this port.
- The music player: the Jukebox accessory (once you've finished the game) and the PlayMusicWindow cheat open
  the mod's music player - play, skip back or forward five seconds, restart, pause, CD names, and set any song
  as the map's ambient, combat, conversation or death music. Music CDs found in the world unlock songs for it,
  kept across games.
- Notes: a fullscreen button on the Goals screen shows only the notes (and back), and F2 at a computer opens
  the notes over the terminal.
- HUD: the Moonlight Blade with its bolts on shows the bio cells left on the ammo display; the belt shows the
  two-mode pistols' mode, the blade's charge, the mod's grenades and mines counted, and a Legendary weapon's
  name in its attributes' colour; the Enlarged Belt option gives 12 slots (wheel to reach the last two), and a
  weapon a script took away goes back to its old slot; infolinks type at the mod's slower speed; things that
  aren't people bark under their item name; medical and repair bot screens close when the bot dies.

### The Nameless Mod: story leftovers, puzzle machines, invasions (November 24)
- Weather: the mod's maps now rain and snow where they say - each PrecipitationZone's own rate, radius, wind
  and sound, snowflakes drifting in its snow zones (with crunching footsteps), and rain or snow seen past the
  windows of sheltered rooms along the map's node lines. In a cut scene it falls round the camera, so the
  arrival at the ABI complex snows. A sky box set to turn (the space station's) turns.
- Day two: AJ changes his clothes when he takes Kevo's body (and keeps them), Sol's bar is burnt out, the other
  bank customers have been paid, and the Citadel's maze picks its exits and shakes once the lava rises -
  breaking loose wall segments, swinging what hangs, knocking barrels and dropping rock and lava from above.
- Day three: the underground music runs backwards when the story says so.
- Day four: the station's TVs show a live census, the solar fins tilt back and forth, Trestkon is set alight for
  his cut scene, the welcome voice plays, the Narcissus error box ends the game, and New Game Plus starts over
  keeping the ABI shop's vouchers and accessories.
- Puzzle machines: the generator control panel (flip generators until all five run, then Solve - three presses
  is the perfect solve) and the AI packet consoles in the Citadel and on the station (their own layout, the
  ICE Breaker from Advanced hacking on, static as the console shuts down, its screen changing once solved).
  They stay solved in saves.
- Invasions: once an ending has been reached, and with the Invasions option on, the maps' invasion triggers may
  summon a hostile rogue that shadows you with a random loadout and look; the warning names it, and taking it
  down is worth 50 skill points.
- Inventory: the fists and accessories windows - pick a glove kind you have the skill for, and see the passes,
  disk, ID card, USB stick, vouchers, binoculars and poster tube you carry.
- Notes: a search box over the notes list; the Black ICE goal is hidden in DXI.
- Keypads: Shift+3 / Shift+8 (and ' and the keypad's *) press # and *, Backspace takes a digit back, the
  Alternative Keypad option lays the digits out like a calculator, the Keycode Manager types a code it finds in
  your notes, and the pad closes when you die or leave the map.
- Music: the second ambient track once a map's story flag is set, and the alternative soundtrack option.
- The compass points at the space station's north marker.
- Fix: the compass kept the first map's north on later maps.

### The Nameless Mod: the rest of the port (November 23)
- Legendary mode: weapons roll for attributes the first time they are met (the class's own chance and list, read
  from the mod), enemies' weapons too - a pawn with a legendary weapon aims steadier and takes less, and its
  weapon keeps its attributes when you take it from the body. The attributes change the weapon's numbers (rapid,
  long, precise, enlarged clip, lubricated, docile, wild, silenced, zoomed, directed, tracking, lightened,
  environmental, panicked), its hits (lucky, desperate, armour-piercing, puncturing, the sworn-enemy doubles,
  blinding, paralyzing, embiggening, venomous, frying, crazed, immolative, pinpoint, leeching, energized,
  explosive, dismantling, assassin's, valiant, ruthless, focused), its projectiles (swift, intense, penetrative,
  double-barreled), and you (fleeting, quaking, luminous, resourceful). The inventory shows the weapon's title and
  what each attribute does.
- One-off weapons: the Moonlight Blade's bolts (Change Ammo; a bio cell a swing), both pistols at once, laser
  beams, the Gibinator's blast in front of the muzzle, and mines, trip bombs and the black box only ever go on a
  wall.
- Enemies' augmentations: cloak (always, when hurt, or in a fight), healing when hurt, speed and combat strength.
  Nightmare mode: enemies that leave a body get up again 25 seconds later unless it was blown apart or carried off.
- World: zones with their own gravity and the triggers that change it, water that can be switched on and off,
  fans that spin up and down and blow the air of their shaft about (and kill at speed), floors that break under
  you, screens that swap or cycle pictures, two computers playing Pong on a wall screen, moth swarms, forum guests
  wandering in, and maps with several skies (each zone shows its own).
- The in-game web: all 146 pages load - each page's own layout code is read from the mod and run once as a data
  loader, so text, pictures and links sit where the mod puts them; back and forward, scrolling, and each
  terminal's own start page. The user database (WHOIS) is in too.
- The password cracker: with password cracking on (and always on the two Greasel Pit machines) a hack only shows
  each account's password with part of it starred out - less the better your hacking - and you type the rest.
- New game: the mod's portraits and its Coat, Eyewear, Vest and Boots buttons; the accessory boxes and coat bags
  hidden in the maps unlock more for good. What a look means in meshes and textures is read from the mod.
- The mod's settings (auto-saving, paranoid reload, password and keycode managers, epilepsy reduction and the
  rest) and its item refusal list are in Settings > Enhancements under "The Nameless Mod" and "Item Refusal".
- The terminals' text programs: the GSI command line with its little file system (cd, dir, read, del, echo,
  help, the access levels of the three accounts, and the admin's thread delete that ends the second day's job),
  the editing archive that summons one item a day (its weapons always legendary) and the ABI assembly line that
  makes the gun the third day's event hands out; the scripted Narcissus chat (its conversation is read from the
  mod) and a real IRC client (the mod's server and channel, nicknames, /me, /msg, /join, the CTCP answers for your
  game records); and the idle game, The Idle Mod (targets, loot, selling, weapons and their mods, lockpicks and
  passwords, quests, places and bosses - its tables are read from the mod; progress is kept between games). Its
  windows share one terminal window here instead of spreading over the whole screen.
- The accessory shop page sells and puts on its coats, eyewear and vests (with the mod's yes / no boxes and
  prices), and the trivia page asks its thirty questions and keeps score.
- The last Legendary attributes: incendiary shots leave fires burning where they land, irritating and gaseous
  explosions leave tear or poison gas, messy weapons blow apart what they kill, faithful weapons level up every ten
  kills (steadier, and at five a cone), and shrunken weapons take one column less in the inventory.
- Advanced track movers (their own time for every key) and track movers that loop while triggered. No shipped map
  uses them, so they have not been seen in play.
- The new-game screen shows the chosen look in 3D, turning, over the portrait.

### The Nameless Mod: weapons, items, creatures and world (November 23)
- Its weapons and items behave as theirs: the mod's own copies of Deus Ex weapons and consumables answer to the
  original rules, plus the mod's differences - taser slugs, sabot slugs fire one projectile, weapons that need air,
  the hide-a-gun and the fire extinguisher are gone once empty, the rifle's hip-fire penalty, the mod's standing
  accuracy and shot bloom, the Dai Katana hurts its user, beans, ketchup, coffee, red bio cells, the gas mask,
  Duo Damage and the Loller Skates.
- Its damage rules for people and robots: stun gloves, tasers, the fat rifle (people swell and burst), the
  Gibinator, the temporal weapon (people fade out), rice bags to a bare head, helmets, the mod's backstab and stun
  multipliers, firewall programs hurt by EMP, augmented enemies' shields and bioenergy, aliens and the mod's own
  Karkians, Grays, Greasels and rats treated as the creatures they are, more bosses that blow up when killed.
- Napalm and concussion glops stick where they land and go off on their fuse.
- World: decal spawners, lava spitters, the laser turret, tranquilizer trip mines (a beam that poisons who crosses
  it), track movers, barricades, knockable doors, credit readers (pay or bypass), the mod's keypads, medical and
  repair bots, guard points, its own particle generators, triggerable teleporters and path triggers, and eight more
  trigger classes (shouted conversations, loud noises, notes, cut-scene sound and shake, weapon detectors, turret
  switches).
- Conversations: "how many did you kill" checks read the maps' body counts as the mod does (they were always
  false), cycling replies play in order, a finished conversation fires its "_Stopped" triggers, goals can be
  updated, the player's credits show while choosing, infolinks use the mod's own speakers and portraits.
- Terminals with a printer attached can print an email (it goes to the DataVault).

### Ragdolls, mods, menu (November 22)
- Ragdolls fall like people instead of loose capsules (ideas from Euphoria-style active ragdolls): every joint has
  muscles that hold the pose the body was hit in and let go over a fraction of a second (knees first, then the arms,
  the trunk and neck last), so a body crumples instead of flailing. Each joint's relative spin is damped, more as the
  body settles, so limbs no longer whirl or buzz on the floor.
- Anatomical joint ranges: the shoulder, hip, spine and neck cones are centred on the limb's real range (hips flex far
  forward and barely back, arms can't swing far behind the back, the neck nods more than it tips back) instead of on
  whatever pose the body died in, with tighter twist limits - no more corkscrewed thighs and arms.
- Real segment masses (trunk heavy, hands and feet light) and a raised spin inertia along thin limbs (they spun about
  their own length), and 10 solver substeps instead of 6.
- Lay D Denton is no longer turned on by other mods (GitHub #71): a copy of her package in another mod's folder (or
  the old launcher's generic Mod Folder line pointing at another mod) made the game treat her as installed, which
  broke Augmentique's JC. Mods' code packages now load only when that mod is on, the Mod Assets scan only takes Lay D
  Denton from a folder of her own, and Augmentique only looks in her package when she is on.
- The main menu's background is always the game's own title map, also with Lay D Denton on.
- HUD: a conversation / InfoLink window coming back on screen always redraws at once (it could show its last
  picture from earlier for a frame or two - a possible cause of a face flashing up between conversation lines).

### Riding movers (November 22)
- Standing on a moving platform carries you with it (GitHub #73): the Liberty Island forklift used to push its
  collision up into JC, so he sank through the forks unless he kept jumping. A player whose floor was a mover that
  moved this frame is moved (and turned) with it, as Unreal's based actors are.

### Steadier frame times (November 22)
- Guards switching weapons no longer rebuild their gun model: the one put away is kept hidden and shown again
  (it was a 5-7 ms hitch every few seconds in fights), and at most 3 new gun models are built a frame.
- The HUD's big CPU-drawn windows (InfoLink, conversation boxes, info, log) take turns: one redraws a frame, the
  others show last frame's picture for up to 2 frames (several at once made 10 ms spikes).
- Rain: the drawn-roof map is built when the map loads, not when rain first starts (a 15 ms hitch mid-play), and the
  sky-height cache works out at most 48 new cells a batch.
- JC's conversation puppet keeps his animated mesh between conversations (a ~20 ms hitch at each start).

### Classic / Modern switch (November 22)
- The switch no longer waits on pipelines that never compile (a shader that never loads keeps Bevy's pipeline queued
  for ever): those count as stuck after 2.5 s and are logged by name. Before, the loading screen and the frozen frame
  each ran out their caps (6 s + 8 s) on the PC.
- After the in-place reload the switch waits for the loading screen's settle, then runs 0.6 s of game time under the
  frozen frame (shadow lights, halos, people, fog in place) and wipes once 4 frames in a row are calm; cap ~4.5 s.
- Grass still growing and weapon view models still warming hold the frozen frame; shadow lights and light halos jump
  straight to their state under it (no fade-in after the wipe). Trees and the skyline aren't rebuilt on the old map
  while the new one loads.
- Bevy compiles every render pipeline on the async compute pool, which had one thread: the ~80 pipelines Modern
  needs compiled one after another. It now has 2-4 threads (a quarter of the hardware threads).
- REMASTER log lines carry the time of each step; the profiler prints pipelines made / compiling / stuck.

### Performance pass (November 22)
- **The whole level now shares one lightmap slot on the GPU.** Bevy gave every lit piece of the level its own
  lightmap slot even though they all read the same lightmap, four to a group, and rebuilt a binding for every group in
  every render pass every frame - thousands of allocations a frame on the render thread, and level pieces in
  different groups could never be drawn together. A small patch to Bevy (`vendor/bevy_pbr`, marked as modified) shares
  the slot: Liberty Island's opaque world went from 31 draw batches to 5, about 78 draw calls a frame to about 35.
- Measured on a Ryzen 5 3600 + RTX 3050 (Classic, 1080p, every mod, Lean Rendering on, before the lightmap change):
  6.3 ms a frame (158 fps), 99% of frames under 7.9 ms. Bevy's sync points cost nothing measurable there.
- Conversations no longer copy every speaker's state each frame to aim the camera.
- **Pawns standing still cost less.** Every pawn rewrote its position every frame, even standing still, so Bevy treated
  it, its gun and every part of its model as changed (moved again and sent to the renderer again). Pawns now write
  only when they move (on Liberty Island most of them patrol, so there it saves little; quiet places gain more).
  Resting pawns also skip the walking physics (a collision sweep and a floor check against the level, every blocker
  and every mover) and check the floor every quarter second instead, or at once when a mover starts moving.
- **Static Batching**, a new setting on by default (*Settings > Display > Advanced* and *Enhancements >
  Performance*): decorations that stay put and share a texture are drawn as one mesh per part of the map (it was part
  of Lean Rendering, which also changes how dynamic lights look). Anything that moves, breaks, is relit or casts a
  real-time shadow is taken out of its batch at once (a part given shadow layers used to be drawn twice).
- **Lean Updates is on by default**: it only leaves out work that changes nothing on screen (redrawing windows that
  haven't changed, posing birds and rats nobody sees). Settings files written before get it switched on once.
- The dynamic light pool, the crosshair's accuracy brackets and the inventory cursor no longer rewrite their lights /
  UI nodes every frame (a changed UI node runs Bevy's whole UI layout again); smoothly turning pawns settle exactly.
- The Nameless Mod's own systems are skipped by Bevy outright while playing Deus Ex.
- A class's settings (its default properties with the mods' changes) are worked out once and then shared, instead of
  being copied and searched for again each time - about 40 places that run every frame asked for them.
- Profiling: the profiler (DXVIEW_PROF) now reports how each schedule is built (systems and the sync points where every
  worker thread waits) and how many UI nodes, lights, visibilities and transforms change a frame;
  `PROFILE_OPT.bat` measures Liberty Island with and without Bevy's automatic sync points.
- Removed 14 functions nothing called any more.

### Mod manager with installer support
*Settings > Mods* lists every mod DX RUST supports, with its authors and a *Get It* button that opens the mod's own
page. Save the download in your Downloads folder and press *Install*: DX RUST unpacks zip and 7z archives and the
7-Zip / zip self-extracting `.exe` installers itself (pure Rust, on Windows, Linux, the Steam Deck and macOS) into its
own Mods folder and switches the mod on - no Windows PC needed to run an installer and copy files over. *Turn
On / Off*, *Remove* and a restart prompt complete it. The launcher's Mods page gained *Install Download...* for a file
you pick. RAR archives and Inno Setup / NSIS / MSI installers are recognised and you're told how to unpack them.

### The Nameless Mod mode
The launcher's new **Game** row plays The Nameless Mod (Off Topic Productions) from your own copy of it: its maps,
characters, decorations and items, both halves of its conversations with their speech, and its Ogg soundtrack
(ambient, combat, conversation and death tracks). Trestkon starts in his apartment; saves are kept apart.
*Settings > Mods* switches between Deus Ex and The Nameless Mod in game (*Play It* / *Play Deus Ex*, then a restart),
and installing it there offers to start it straight away.

Its gameplay is being rewritten piece by piece. Done so far: enemies and items appear or not by the difficulty you
picked, as in the mod; characters, bodies and datacubes it keeps out of the world wait until the story brings them in;
its own trigger classes and its elevators work; and the mission scripts of the whole story, written anew for DX RUST:
Mission 20 and 22 (both days in Forum City - who is where after each choice, sealed and opened doors, private
messages from your contacts, goals closed when the person behind a job is taken out, rewards, the hostage crisis and
the kidnapping in the slums, the air-traffic-control landing, the cult jobs, Firewall Alpha's four-phase fight in the
registration office with its reinforcements, the UC constructions including the quad rocket launcher, the Citadel's
lava), Mission 21 (DXI), Mission 23 (the ABI complex: the archive's code, the rescue jobs, being captured in the
ruins, the mirror-Trestkon fight), Mission 24 (the space station: holograms, Kylie and Deus Diablo, the respawning
GameSpy firewalls and their switched loyalties, the airlocks, the station shaking apart) and Mission 25 (the training
course, the endings and the epilogue with their forced conversations). Guards noticing you clear the mod's "not
seen" flags. A new game opens with the mod's own intro and its scripted camera sequences, the Forum City sewers flush
what's lying in them, airless zones (the space station's decompressed hallway, until the air pumps come on) leave
you holding your breath, and the arena's Quad Damage (x4 damage) and Ring of Shadows (unseen) powerups last 30
seconds. The endings show their closing quotes, the slow-motion scene slows the game and its sounds, and the
story ends on the mod's own credits (its banner, its credits text and its credits track, read from your copy).
Its books, magazines, newspapers, notebooks, datacubes and papers can be read: frobbing one turns to its next page
(with the page count and hints under the text, and bold titles), adds its note to the DataVault the first time, and
papers that clear themselves away go once read. Its personal, public and security terminals, laptops and monitors
open as their Deus Ex counterparts with The Nameless Mod's own network names and logos, and the public terminals
list Forum City's news bulletins as the story makes them true. Its vending machines and shop counters open their
product list with prices, descriptions, what you already have and the stock left, take your credits (or the ABI
vouchers in Mission 23) and drop the product out of the slot. Its ATMs share one set of bank accounts across the
whole game and the broken ones say they're out of order. Easter eggs are recorded for good and give 50 skill
points. Books pick one of their four covers.
Trestkon's own systems: his skills and augmentations are The Nameless Mod's own sets (each maps onto the Deus Ex
rule it builds on, and Swimming is better from the start); his bare fists are always with him - a left click with
empty hands raises them, and the four kinds of glove found in Forum City (spiked, shock, stun and ban) are worn by
Change Ammo once his Fists skill allows: spiked hits harder and draws blood, shock gloves knock robots out as an EMP
blow, stun gloves stun for a few seconds, ban gloves remove whoever they hit; a punch presses buttons and switches.
Chemicals and a wine bottle make a Molotov with enough Demolition. Every credit earned counts for the subway-pass way
out of Mission 20, and a new game hands him the downtown map, his locker key and his bank PIN. The Radish Adventure
bonus level plays as the mod's side-scroller: seen from the side, left and right to run, up to jump, held on the
course's line round its corners, with lives, two health radishes and immunity after a hit, radishes to collect (a
life every hundred), its moving platforms and its own HUD; dying costs a life and restarts the level, and saving is
off while it runs.
In the Radish Adventure the enemies are held on the course's line too, the level's loose weapons and ammo hover
and spin, unlit, a weapon fired shows its name and rounds left (and is gone once a weapon with a clip runs dry),
and Trestkon is drawn as a blue outline through anything that hides him from the camera.
Also now: the ABI base's cinematic Cerberus guns and the SAM site, the warp-zone mazes, the fades in the ending
scenes, the combat and stealth bonus missions (timer, par and the invader banner), the ban effect (ban gloves and
the endings' scripted bans fade a pawn out in a scorch mark and smoke; the PDX ending's ScaraKing loops his shocked
pose), dragging chemicals onto a wine bottle in the inventory to make a Molotov, and visible breath in the cold
ABI maps (people breathe out small puffs; Trestkon too in conversations there). AugBot takes over the nearest robot
the mod marks dominatable within its reach and lets you drive it with the movement keys while you stand still;
AugAimbot looks for a hostile target in sight (every second, down to every 0.2 s at its top level), turns your view onto it, crouches for small
targets, fires, reloads, switches ammo or (from level 4) weapons and uses medkits and bioelectric cells, with its
red "tracking" label and dotted line on the HUD. The mod's achievements are earned and kept across games, with its
own Achievements screen (by category, sortable, descriptions, hidden ones until earned) on the main menu's
Achievements button. Computers with games get the Applications button and the game list. Playable on them: Lights
Out, Pong (against the computer, which works out where the ball will meet its side), Breakout (the mod's own levels,
passcodes, powerups and scoreboard), Tetris (its pieces, ghost piece, next piece and speed levels), the AI packet
puzzle (slide the packets until the key one reaches the exit; Reset and Switch layout) and The Nameless Text
Adventure. Records are kept as in the mod, and the bonus computer room's TV shows your best Tetris, Pong, Breakout
and Lights Out results. Pieces of these games that exist in the mod only as code (Breakout's levels, the Tetris
pieces, the puzzle layouts) are read from your copy at start, never shipped. A hovering robot under AugBot now flies
up and down as well (Jump / Crouch).
The mod's difficulty menu replaces Deus Ex's: Harmless, Challenging, Painful and Punishing each set how hard you're
hit, how tough its people are, and which of a map's enemies and items appear, as in the mod; Custom opens its custom
difficulty screen (player health, NPC health, item and NPC amounts, Legendary and Nightmare - those two need 16
easter eggs found); Extras opens the bonus modes (computer room, stealth and combat missions with their own
difficulty menus, the Radish Adventure), each unlocked by the easter eggs you've found. Nightmare makes the mod's
people run faster, fire twice as fast and aim better.
Not yet: the fake and real IRC, the in-game web pages, the WHOIS lookup, the DXI / DXE / ABI file-system games and
the clicker game (their buttons stay greyed), the packet puzzle as the AI core's story device, Legendary's weapon
attributes and Nightmare's respawning enemies, and the mod's options, new-game and persona screens (Deus Ex's are
used).

### Fix: thrown bodies could only be picked up once (#72)
A body you'd thrown down couldn't be picked up or searched again (in training, the knocked-out trooper put down on
the floor could never be got back onto the med bed). The body now stays in reach wherever it lands.

### Fix: Augmentique outfits with missing pieces (#71)
An outfit texture DX RUST can't draw no longer leaves a hole in JC's outfit: the search goes on to the game's own
skin of that name, as the mod's own lookup does when a texture isn't there. Any texture still missing is named once
in the run log.

### Run logs, portable mode and data folders
Every run writes a log to a `logs` folder (the newest ten are kept), and a crash leaves its own `crash-<time>.log`
beside them - attach them to a bug report. Where your settings, saves and logs live: beside the game when that folder
can be written to, otherwise in `%LOCALAPPDATA%\DX RUST` (Windows), `~/Library/Application Support/DX RUST` (macOS)
or `~/.local/share/dx-rust` (Linux). An empty `portable.txt` beside the game (beside `DX RUST.app` on a Mac) keeps
everything next to it.

### Controllers through SDL3
Controllers are read through SDL3 when it's there (the Windows release ships `SDL3.dll`; Linux and the Steam Deck
use the system's), which knows far more pads by name; without it the old controller code reads them. A DualSense
stays with DX RUST's own code for its adaptive triggers, speaker and haptics. The setting *PadBackend* = 1 goes back to
the old code.

### RecompLauncher support
DX RUST can be added to RecompLauncher: `recomplauncher.json` describes the game folder, how to start it
(`--game <folder>`), its settings file and a page of display settings, and ships in every release package. The game
answers RecompLauncher's Big Picture and controller hints, and exits with a clear message (code 2) when the folder it's
given isn't Deus Ex. Unlocks are reported to RecompLauncher's achievements (Recomp Achievements: all 50, with
points; loading a save or using the debug menu's cheats is reported too, as its rules ask), it shows where you are,
and its setup can check your Deus Ex files first (`--prepare`: every package opened, a damaged or missing one named).
Release files are now named `dxrust-windows-x64.zip`, `dxrust-linux-x64.tar.gz`,
`dxrust-macos-arm64.zip` and `dxrust-android-arm64.apk`.

### Multiplayer: downed, revive and interrogation (Modern deathmatch)
In a Modern deathmatch a blow from a non-lethal weapon - the prod, the baton, pepper spray, gas, tranquilizer darts -
that would kill leaves a player down instead: on the floor, weapon away, for 30 seconds, then he comes round with a
little health. A teammate's medkit gets him up at once; any hit finishes him (and the finisher gets the kill); a
rival who uses a multitool on him for four seconds makes him talk, and every other rival shows on the interrogator's
screen for 15 seconds. Downing a rival counts as a takedown. A new Match Settings choice, Downed State, turns it off.

### Multiplayer: light and sound as cover (Modern deathmatch)
A rival standing in the dark no longer gives himself away through the HUD: his name tag stays off and the crosshair
doesn't turn red on him until you could make him out by the same light rule the guards use (thermoptic camo hides him
outright; anyone brushing past is seen). A new Match Settings choice, Sound Radar, shows rivals' gunfire and running
footsteps as marks round the crosshair pointing where they came from; crouching, walking, quiet feet and silenced or
melee weapons stay off it.

### Multiplayer: name-tag colours and calling cards (Modern deathmatch)
Deathmatch characters earn name-tag colours and calling cards from their record - kills, takedowns, wins, matches
played, teammates healed and credits earned - and pick them on the character screen. Others see your name tag in your
colour (Team Deathmatch keeps the team colours); the player you take down sees your card, and everyone does when you
win the match. Twelve cards, all our own designs.

### Weapon mods show on the weapon
A silencer, scope or laser sight fitted to a weapon now shows on it, in your hands and in other players' hands, as
simple parts sized to each gun (the laser's lens lights while it's on). With the Visible Attachments mod installed its
own modelled parts are used instead; HDTP's weapon models aren't fitted yet.

### Multiplayer: the living level (Modern deathmatch)
In a Modern deathmatch the level's own security is a third side. Cameras, turrets and guards are neutral to every
player until one of them gives a reason: shooting where staff can hear, a camera seeing a drawn weapon, being
seen with a lockpick or multitool, or hurting staff. Each player has his own heat: suspicious, then wanted, and
only a wanted player is hunted; out of sight the heat drains away. Becoming wanted raises the alarm: a news line
for everyone and a mark on everyone's screen where he was seen. Hacking a camera or turret (or switching it at a
security computer) makes it yours and your team's for two minutes: your turret shoots your rivals, your camera
marks them for you. On Full, guards walk the patrol routes the multiplayer maps already have. A new Match
Settings choice, Level Activity (Off / Light / Full), sets how much of this is on; deaths to security don't
cost a point. Shown on screen: "SECURITY: SUSPICIOUS" or "WANTED" under the compass.

### Multiplayer: loadouts and progression (Modern deathmatch)
Modern deathmatch characters now earn credits for kills, non-lethal takedowns, assists, hacks, heals, matches
and wins, with this match's breakdown on the results screen. Deathmatch Character > Loadouts... builds loadouts
on a points budget everyone shares: up to three weapons, items, skill levels above Trained, up to three
augmentations, and weapon mods. Start from one of six classes - Infiltrator, Netrunner, Enforcer, Medic,
Saboteur, Marksman - each with a signature perk. Credits unlock the strongest weapons and augmentations; kills
with a weapon unlock its mods. A new Match Settings choice, Loadouts, can lift the budget for private rooms.

### Swimming: breath at the surface
Swimming against a wall, a dock edge or a ceiling no longer pulls you under: each bump stepped the swimmer down a full
step height instead of only the height it had stepped up, so near structures JC sank in short jerks while the view
stayed above the water, and the breath bar kept running down. The "head under water" test now also uses the same
eye height the camera sits on.

### Multiplayer: leaving a deathmatch goes back to the title
Leaving a deathmatch or team deathmatch room (Leave Multiplayer) now ends the match for you and returns to the main
menu on the title screen, for the host too. Before, the host stayed on the arena map, playing it alone as a single
player game. Leaving a co-op room is unchanged: the host keeps playing his own campaign, joiners go back to the title.

### Android: a simpler drawing path on Mali phones
A Mali phone closed when Training or a new game loaded its first map. On Mali GPUs the game now draws without
GPU-driven indirect draws or GPU culling, poses characters on the CPU instead of in a vertex shader, and saves without
the load screen's thumbnail picture (no read-back of the screen). Other phones are unchanged.

### Android: more detail in startup.log
Loading a map now writes each step (requested, read, built, first frame, settled) with the app's memory use and the
phone's free memory to `Android/data/com.dxrust.game/files/startup.log`, to track down a crash on some Mali phones
when starting Training or a new game.

## v0.13.1

Android hotfix.

### Android: the game no longer drops to the background at start (#62)
On some phones and handhelds (so far Snapdragon ones) the game went to the background as it started, with its
music still playing and nothing on screen. Fixed:
- The activity is never torn down and rebuilt for a configuration change (controllers, display, refresh rate,
  fonts, locale...), never split-screen or freeform, and the old full-screen window flag on top of the full-screen
  theme is gone.
- Bindless materials are off on every Android GPU, so every phone takes the same drawing path.
- The game no longer quits because its window went away; if Android does end the activity, the whole app ends
  with it (no music left playing with nothing on screen), and the music stops whenever the game isn't on screen.
- `Android/data/com.dxrust.game/files/startup.log` now lists every activity event (start, pause, stop, window
  created / lost...) and any request to quit, for future reports.

## v0.13.0

The highlights since v0.12.0 (the detailed notes for each day follow):
- **Classic multiplayer**: the original multiplayer patch rebuilt, with no mods. Deathmatch, Basic, Advanced and
  Custom Team Deathmatch play by the original's rules and numbers (read from your own install): three-region
  damage, skill points and augmentations earned by kills, the original skill-buying screen, death screen, notices,
  scoreboard and win screen, team outfits, Player Setup, and turrets and cameras that belong to whoever switches
  them on. The Host Room now asks for Classic or Modern first. The plan for what's next is in
  [MULTIPLAYER_ROADMAP.md](MULTIPLAYER_ROADMAP.md).
- **Smarter enemies, faithful to the original**: guards run out of ammo by default, pick their weapon as the
  original does, reposition after every shot, reload, check their line of fire and lead moving targets. Every
  ported piece of the AI is now marked with the original function it follows, and a tool compares the two.
- **Display settings in the Display menu**: Frame Rate Cap, Field of View and Upscaling, plus an Advanced screen.
- **Fixes** from GitHub issues #39-#62: hazards that never hurt (77 damage triggers), guards who saw too far,
  gunfights where guards stood still, overheard conversations, mirrors, Linux windows, Android start-up, the
  headless lobby server, and more.
- **Performance and memory**: less video memory and render-thread work (wgpu's indirect-draw check off on
  Vulkan / Metal), a lower memory peak while loading, half-size sound memory.


### Classic multiplayer: the original deathmatch (November 11)
- Host Room now asks for the look first. Classic offers the original game types: Deathmatch, Basic Team DM (every
  augmentation, Advanced skills), Advanced Team DM (skill points and augmentations earned by kills) and Custom Team
  DM; Modern keeps our Deathmatch and Team Deathmatch. Classic matches need no mods (the room turns them off).
- Classic plays by the original multiplayer patch's rules, read from your own install: every weapon, skill and
  augmentation takes its multiplayer numbers; damage lands in three regions (head x2, legs, body) with no difficulty
  scaling; the sniper rifle hits hard only through the scope; you start with a medkit, lockpick and multitool and
  six seconds of protection; kills bring skill points and augmentations; weapons stay where they lie for everyone and
  other pickups come back after their respawn time.
- The original's screens: buy skills with the number keys (Skill menu key, B), "Skills available!", the death screen
  with "Press <Fire> to restart" and the killer's details (L), the centred notices ("You hit your teammate!", "Only 4
  more kills, and X will win the match!"), the original scoreboard and win screen.
- Team games dress everyone as UNATCO troopers or NSF terrorists; in Deathmatch pick JC, an NSF terrorist, a UNATCO
  trooper or an MJ12 agent in Player Setup (Multiplayer menu, or Character in the Host Room).
- Turrets and cameras work as in the original's multiplayer: off until someone switches them on at a security
  computer, then they're his - they never shoot him or his team - and they can't be destroyed.
- Grenade, mine and turret kills now go to whoever threw, planted or owns them.

### Multiplayer groundwork (November 11)
- Map data can now hold per-mode spawn sets, play-area blockers, objective spots, loot tables and codes made fresh
  each match (for the modes to come).
- Deathmatch characters keep an operative profile: credits earned by kills, heals and matches, weapon mastery,
  unlocks and loadouts (the store comes with the new modes). The Record row shows your credits.
- Network budget: `DXVIEW_NETBUDGET=1` prints the bytes sent per message kind every 5 s; big decoration updates go
  in smaller pieces.

### Enemies run out of ammo (November 10)
- "NPC Finite Ammo" is now on by default, in Classic too, as in the original: guards use up the ammo they carry,
  switch weapons when a gun runs dry and draw their knife, baton or crowbar when nothing is left. Existing players
  get it switched on once; turn it off in Settings > Enhancements for the old endless ammo.
- Weapon choice follows the original SwitchToBestWeapon fully: a weapon's damage type against the enemy (EMP and
  scramble grenades only at robots, no gas at robots or at someone already gassed or stunned, explosives preferred),
  the enemy's own weapon range, projectile weapons' real ranges, and bUseFallbackWeapons (Howard Strong fights with
  his knife even with a gun). As in the original, a guard with a loaded gun keeps it at close range: melee comes when
  the guns are empty.

### Display settings in the Display menu (November 10)
- Settings > Display now has Frame Rate Cap, Field of View and Upscaling beside Vertical Sync, and an Advanced...
  button for Anti-Aliasing, HDR Rendering, Real-Time Shadows, Lean Rendering, Lean Updates, CPU Worker Threads and
  the FPS Counter. They're the same settings as on the Enhancements list, which still has them too.

### AI checked against the original, part one (#48, November 10)
- Every ported piece of the pawn AI now carries a marker naming the original function or state label it follows,
  and `tools/ucaudit/ucaudit.py` lines the original UnrealScript (extracted from your own install) up with the Rust
  code: what is ported, what is missing, and which numbers in the original never appear in the port. See the README.
- Gunfights follow the original Attacking state code: a guard asks where to stand after every leg and every shot,
  and keeps asking while its gun isn't ready (between shots, reloading), so it repositions, closes in along the paths
  or takes a random step toward you the way the original does, instead of standing still until it runs dry.
- Guards check the line of fire before shooting (AICanShoot / AISafeToShoot): no shots through a friend, an
  explosive barrel, a tough crate or a solid door; projectile weapons lead a moving target and respect their
  projectile's own ranges (a rocket isn't fired at point blank); they keep shooting at where you really are for the
  few seconds before they lose track of you, as long as the shot is clear.
- Guards reload every clip, as in the original (NPCs still have endless ammo unless "NPC Finite Ammo" is on); the
  reload is when they move.
- Animals take damage like the original's: straight off their health, with no head shots or lost limbs.
- Knocked-out people give the unconscious groan instead of a death scream, and nobody hears it.
- Alarms: a guard who answered one alarm answers the next, a search ends before the klaxon calls it again, and
  unarmed people react to alarms and loud noises too.
- A gassed or stunned guard who is shot snaps out of it and fights; a second prod doesn't stun again; no flinch
  animation plays while gassed, stunned or burning. Paul takes no fire, stun or knockout damage and little from gas;
  Paul, Anna, Gunther, Walton and MJ12 commandos are never gassed or stunned into helplessness.
- Civilians who find a body run away from it (and from the killer) instead of walking up to look.
- Followers (orders Following) keep following: within about 180 units, stepping back after a second when you stand
  right on them, instead of stopping for good the first time they reach you.

### Android: starts minimized (#62)
- On Android the game window now asks for full screen outright, and a log of the start-up (`startup.log`) and any
  crash (`crash.log`) is written to `Android/data/com.dxrust.game/files/` to find out why it minimizes on some phones.

### Fixes from GitHub issues #54-#61 and the list (November 8-10)
- Achievements no longer unlock in deathmatch (#57): nothing is earned in a versus match or on a DXMP map.
- Reset All on the achievements screen (main menu > Achievements) clears every character's achievements, after a
  yes / no box.
- Throw the item in hand with the middle mouse button (#58), as in the original ("Drop item" in Customize Keys): it
  is thrown forward (harder with Microfibral Muscle). The key ring and a carried body can't be dropped this way.
- Dying with an item in hand (medkit, lockpick...) no longer lets you use it with Fire (#60).
- EMP disables tripwires and laser beams (#61): a confused laser or beam trigger trips nothing.
- The spinning logo on the main menu is lit all round (#59): it was lit once as it stood when the menu opened and
  never again as it turned.
- Classic faces aren't dark brown any more: mesh lighting uses Unreal's falloff (bright close in, then a smooth curve
  to the light's edge) and its x1.5 glow, instead of a straight-line fade that left people half as bright.
- Controller: Select closes the inventory instead of closing and reopening it. Under Steam (#54), the arrow / Enter /
  Escape keys Steam Input sends for a DualSense the game already reads directly are ignored while the pad is in use,
  so menu entries no longer skip.
- Android (#55): on phones whose GPU drivers can't cull on the GPU (older Mali and Adreno drivers) the level is culled
  on the CPU as usual - it wasn't drawn at all there - and binding arrays are turned off when the GPU's limit is too
  small for them. The log now prints the GPU's name, driver and limits.
- Mirrored stairs: clipping a reflection a hair past the mirror cut a sliver off the foot of each step standing on it.
  Mirrors with nothing else in their plane are now clipped a hair short of it. BSP faces with a neighbour's corner in
  the middle of an edge (a T-junction) are drawn as a fan round their centre, so the edge can't crack open.

### Fixes from GitHub issues #45-#53 (November 8)
- Guards don't see as far (#47): how visible you are now fades with the square of the distance instead of in a
  straight line, so someone in the Island's night light is picked out from about 1,900 units rather than nearly the
  whole 2,500 of a guard's sight, and from less in the dark. Guards also have the vertical field of view the game
  gives them (160 degrees across, 70 from top to bottom, looking level: they don't see you on a ledge high above them) and
  its smallest size they can make out (one degree across). Set `DXVIEW_SIGHT_FALLOFF=1` for the old fade.
- Guards move during a gunfight (#48): after each shot a guard picks where to stand, as the original does
  (ScriptedPawn.ComputeBestFiringPosition, which only Smarter AI ran before): one farther off than its weapon's range
  (at most 1,000-1,200 units) steps closer, one in your aim may side-step it, and those that sprint (UNATCO troops
  often, NSF now and then) dash sideways - instead of standing and firing until the clip ran out.
- Overheard conversations stop when someone in them turns to fight, raise the alarm, look for someone or flee (#51):
  the original's FirstPersonConversation ends with an AbortConversation when the pawn leaves it, speech included.
- The O2 meter shows only while your head is under water (#52): at the surface it kept counting down (the timer runs
  there, but the original draws the meter only under water).
- A thrown body drops as in the original (#53): half the throw speed, lying the way you face, and it stays where it
  lands. The old strong throw that slides on is the new Modern option "Strong Body Throw" (Enhancements > Gameplay).
- Linux: the window opens centred on the primary monitor and goes full screen on the monitor it is on (#50); it used
  to open at 0,0 (the leftmost monitor) and full screen always went to the first monitor.
- Mirrors: the last of the outside showing along floor / wall corners is gone (#45). Reflections are drawn smaller
  than the screen, so the smooth sampling mixed in a little of what lies past the mirror's clip plane; that empty part
  is now left out and filled from the reflection next to it.
- The lobby server runs headless (#46): `dxlobby` built with `--no-default-features` has no window code (no egui,
  OpenGL or X11) and just serves; `dxlobby status`, `rooms`, `reset`, `stop` and `upnp` control a running server, and
  `--log PATH|none`, `--name` and `--key-file` set it up.

### Conversation Key Light (November 8)
- New in Modern (Settings > Enhancements > Visuals, "Conversation Key Light"): a third-person conversation held
  somewhere dark gets a soft, warm light on the people in it, set on the camera's side, above and a little to one
  side, so faces can be read. It fades in with how dark the spot is (measured like your visibility to guards) and out
  when the talk ends, follows the camera's cuts smoothly, and lights only the people - not the walls - and guards
  don't see by it. JC's own body in Classic conversations now takes dynamic light too (muzzle flashes, this light).
- Talking to someone through the test aid `DXVIEW_GOTO "secs;<Pawn>;frob"`.

### Performance and memory (November 7)
- wgpu's check of every indirect draw is off where it isn't needed: the game names Vulkan outright (Windows when a
  Vulkan GPU answers, Linux, Steam Deck, Android) or Metal (macOS), so Bevy turns the check off as it means to. With
  the default list of graphics APIs, which includes DirectX 12 everywhere, it stayed on: a compute pass per render
  pass, about 200 MB of video memory for its buffers and extra work on the render thread each frame. DirectX 12 (no
  Vulkan GPU, or `WGPU_BACKEND=dx12`) keeps it, as wgpu needs it there.
- The read-ahead copy of the next map (loaded in the background near an exit) waits until the map in play has
  finished loading: started at once, it stacked a second level on top of the first one's upload copies (Liberty
  Island starts beside the boat: the peak dropped from about 1.2 GB of heap to 0.76 GB here). It is let go once you
  walk well away from that exit, and read ahead again when you come back.
- The lightmap's pixels are freed after they go to the GPU, like the textures' (32 MB on Liberty Island), and freed
  memory goes back to the system after each map load.
- Decoded sounds and speech are kept as 16-bit samples, the depth the game's audio has, instead of 32-bit floats:
  half the memory for the same sound (the cache of recent speech holds the same 25 minutes in 64 MB).
- Weapon and debris meshes are decoded once per session instead of each time a character draws a weapon (a dense
  modded model took several milliseconds each time).
- Profiling (`DXVIEW_PROF=1`) reports memory (resident and committed), CPU use in cores, video memory (the
  driver allocator's total and largest allocations, Bevy's textures), what the CPU side keeps of images and meshes,
  and each map's memory. `PROFILE_RESOURCES.bat` runs Liberty Island and the boat to Battery Park with your settings
  and writes it all to `prof_res.log`.

### GitHub fixes (November 7)
- Locks, doors and devices that can't be picked, broken or hacked show a full green bar beside INF, as the original's
  do (their strength is 1.0) (#43).
- The repairbot screen has Recharge before Close, as in the original, and the button bar's filler covers the gap
  after them (#44).
- Damage triggers work as in the original (#39). They were left switched off until something turned them on, but
  the original's start on, so 77 hazards across the game never hurt: the training's toxic pool (10 a second while
  you're in it, on top of the water's own damage), poison gas in the Hong Kong storage and canal and the NYC
  sewers, electrified water in Vandenberg, steam on Brooklyn Bridge Station and in Area 51, radiation in the MJ12
  lab and Area 51, EMP fields and the Vandenberg drops. Valves, switches and panels that turn them off now do
  (UnTrigger actors were missing too), and their state is kept in saves.
- Burning barrels burn you when you bump into them or stand on them (5 a second), as the original's do.
- Mirrored floors no longer show the outside of the level in a thin line along the corners where they meet walls
  and steps (#45): the reflection cut away the bottom 2 cm of every wall standing on the mirror; it now cuts half a
  millimetre.
- Battery Park's harbour shows its water again with Modern Water: the moving surface was see-through over water the
  original draws solid, so the bare harbour bed showed through by the docks. Water by an open-air zone that has no
  sky of its own counts as outdoors (a trace up to the sky decides).
- A chair with someone sitting in it is "too heavy to lift", as in the original (nothing is lifted while something
  rests on it); you could pick up the receptionist with her chair and never put her down.

## v0.12.0

The highlights since v0.11.0 (the detailed notes for each day follow):
- **Multiplayer**: co-op for up to 16 players, with the host's game as the story and one shared world: NPCs, doors,
  switches, alarms, cameras, turrets, mines and bodies. Every player keeps his own character, skills and saves,
  and players can heal each other with medkits. Our own lobby server has room codes and a public browser; long codes
  work without it, players on one network find each other, and the router's port is opened by UPnP. Rooms have
  ready-up, chat and a news feed, and one name per player. Classic rooms switch your mods off while you play.
- **Deathmatch and Team Deathmatch** (up to 8 v 8) on the original's five multiplayer maps, with the original's
  rules and damage from a table. Pickups are balanced so each map has one GEP gun that respawns every two minutes.
  Deathmatch characters unlock Augmentique weapon skins as kill rewards; a Tab scoreboard and the host's Match
  Settings (frag and time limits, what comes next) round it out.
- **Android (Classic)**: an APK for 64-bit phones and tablets (Android 10+) that finds your copied game folder,
  with floating-stick touch controls, a tappable HUD, Bluetooth / USB controllers, optional gyro aim, and Classic
  co-op online.
- **Classic completeness**: the original's datacube window, frob info boxes with lock and bypass bars, the key
  ring's use animation, scroll bars on every persona pane, notes on DataVault images, and the Gore Level and
  Augmentation Display settings.
- **Hazards and the world**: pain zones on every map that switch off as the original's do, water currents, map
  exits that arrive at the right spot, swaying hanging decorations and rolling carts.
- **Combat and animation**: GMDX's NPC combat for Smarter AI (firing positions, strafing, grenades, wider alarms),
  Third-Person Cover, Melee Bash, Smooth Animation, Posable Bodies, and glowing surfaces that light their
  surroundings.
- **Platforms**: macOS on Apple Silicon (thanks to poltak), a Large HUD by default on a Steam Deck, and the
  Release Builder for Windows, Linux / Steam Deck, macOS and Android from one window.
- **Performance**: JohnUzoka's Performance settings from his Nintendo Switch port (Lean Rendering, Lean Updates,
  Anti-Aliasing, HDR, an FPS counter) and his speed-ups. Procedural textures are made off the main thread, sound
  no longer holds up the frame, and the renderer's own bookkeeping runs on one thread.
- **Fixes** from GitHub reports #11, #12, #13, #14, #16 and #37-#40 (training pickups, the key ring, Classic water,
  doors while carrying a body, mouse look, the toxic pool, thrown bodies), plus a burn timer that ran faster with
  more people around.
- Coat cloth is out of the Modern mix; far water in storms is flat.

### Android (Classic) (November 6-7, night)
- **DX RUST on Android**: 64-bit phones and tablets, Android 10 or newer, as an APK (`dxrust-android.apk`), in
  Classic (no mods or Modern features). The first run asks for All Files Access, finds your copied Deus Ex folder on
  the phone or an SD card, and restarts into the game.
- **Touch controls**: a floating move stick on the left half, drag-to-look and tap-to-fire on the right (a finger
  held still keeps firing), Use / Jump / Duck / Reload / Zoom over the right thumb, Lean on the left edge, Menu and
  Items at the top (Chat and Scores in multiplayer). The HUD is tappable: belt slots, augmentation icons, the health
  figure (Health screen), the compass (Goals), the ammo display (change ammo) and the log. In menus and screens a
  finger is the mouse (long press = right click, two fingers scroll), with a button for the on-screen keyboard.
  Android's Back is Escape.
- **Controllers** over Bluetooth or USB, through the same controller code as the PC (our copy of winit hands their
  sticks, triggers and buttons to the game instead of turning them into touches).
- **Gyro Aim** (off by default) and Touch settings (look speed, button size and opacity, vibration) under
  Settings > Enhancements > Touch.
- **Multiplayer**: Android joins and hosts Classic co-op rooms.
- Android defaults: a Large HUD, Lean Rendering and Lean Updates on, HDR off, 60 fps at most.
- The Release Builder and the *Release builds* workflow make the APK on GitHub.
- The game is now a library (`dxview`) that the desktop exe and the Android app both start.

### Deathmatch and co-op fixes (November 6, night)
- **Deathmatch and Team Deathmatch** (up to 8 v 8) on the original's five multiplayer maps (Area 51 Bunker,
  Cathedral, Vandenberg CMD, Missile Silo, Smuggler's Lair), Modern with Augmentique. The original's rules: spawns
  away from enemies, the multiplayer start kit, scoring, frag and time limits, kill lines. Damage from a table
  (headshots with a pistol or rifle kill). Balanced pickups per map: one GEP gun (back 2 minutes after it's taken),
  at most one of each heavy weapon, the rest spread evenly; pickups are shared and respawn for everyone.
- **Deathmatch Character** (Multiplayer screen): name, body (female with Lay D Denton), face, Augmentique outfit,
  record, and a skin per weapon - kills with a weapon unlock its Augmentique skins (10, 25, 50... kills).
- **Scoreboard** on Tab in any multiplayer session: kills, deaths, heals given, streak, ping; teams side by side.
- **One name per player**: a room won't take a second player under a name someone already plays as (the joiner is
  told to pick or rename a character), and the host can't load or make a character under a joiner's name.
- **Match Settings** for the host: map, frag limit, time limit, what comes after a match, team auto-balance; a
  results screen at the end of a match.
- Co-op fixes: floating items no longer jitter; NPCs killed on the host die (and ragdoll) for everyone; mines and gas
  grenades, turrets, cameras, alarms and hacking are one shared world run by the host; on Hard and Realistic a
  fallen player waits 10 s to respawn and the level restarts if everyone is down at once.
- Coat cloth is out of the Modern mix (switched off once); far water in storms no longer shows facets.

### Multiplayer fixes (November 6, evening)
- **Classic rooms with mods installed**: hosting (or joining) a Classic room switches your mods off while you play
  instead of refusing; they come back when you leave. The Look choice says which mods are switched off.
- **Heal each other**: Use on another player with a medkit in your inventory heals him (the medkit's amount with
  your Medicine skill). His name tag shows his health and how many medkits you carry.
- **The host picks his game**: Start Game opens "Host: Choose Your Game" - any character's saves, New Character (the
  character creator), or Play On with the game that's up. The others see the host's chosen name and look.
- Fix: a male JC looked broken (his face on Lay D Denton's body) on the screen of a player who plays Lay D Denton.

### Release Builder (November 6)
- **DXBuilder.exe** (built by `BUILD_BUILDER.bat`) makes the Windows, Linux / Steam Deck and macOS releases from one
  window: Windows on the PC, Linux in WSL (or on GitHub), macOS on GitHub's Macs, with live logs, Cancel, and a
  *Draft GitHub release* button. It replaces `BUILD_RELEASE.bat`.
- `tools/release/build_linux.sh` and `setup_linux.sh` (the Linux build, usable on any Linux too) and the
  *Release builds* GitHub workflow.

### Multiplayer, round two (November 6)
- **Play without the online services**: every room also gets a long code (like `ABCDE-FGHIJ-KLMNO`) holding the
  host's address and his key's fingerprint, so players can join with it even when the lobby server is down. *Copy
  Code* puts it on the clipboard. The game asks the host's router to open its port (UPnP) and says when you need
  to forward it by hand; players on the same network find the host by themselves.
- **Ready-up**: everyone in the room marks Ready, then the host's *Start Game* lights up. The host can remove a
  player.
- **Chat** (Y) and a **news feed** at the top of the screen: who joined or left, who died and who did it, chat lines.
- **Mod parity**: Classic rooms are played without mods; in a Modern room every player needs the host's mods (the
  room says which to turn on or off).
- **Play Offline**: when the online services can't be reached, host and join by long code from the Multiplayer
  screen. After joining, a waiting room shows who's ready.
- **Shared world, round two**: decorations (broken, pushed, carried, thrown) and items dropped in the world are the
  same for everyone; bodies are searched through the host, so each is looted once; joiners see laser tripwires and
  NPC rockets and darts; guards see joiners by their own light, speed, crouch and camo; name tags over players;
  the player list on P; "An alarm was raised!" and how each player died in the feed; a lost host returns you to
  the title.
- `dxlobby` gained *Open port on router (UPnP)*, which forwards 27962 TCP and UDP to the PC running it.

### Combat and animation (November 6)
- **Smarter AI** gains GMDX's combat: firing positions picked between shots, strafing across your aim, sprinting
  sideways and backing off from blades, some guards running round corners gun up, others holding their ground;
  soldiers throw grenades (gas, and for MJ12 also EMP, scramble and LAM) at a player who stays put; alarms are
  heard 3096 units away, soldiers and robots answer any alarm and search where it points.
- **Third-Person Cover**: in third person, Q / E swap shoulders and peek round the wall or corner beside you.
- **Melee Bash** (F): club with the gun in your hands; it can knock a guard out.
- **Smooth Animation**: longer, eased blends between moves for people, JC's body and the weapon in hand, and smooth
  turning; shots and blows stay on the original's frames.
- **Posable Bodies**: take hold of a ragdoll's arm, leg or head with Use and drag it into a new pose.
- **Glowing Surfaces** now light their surroundings: screens, signs and lamps cast their own colour on nearby
  walls, floors and people (baked when the map loads; nothing extra per frame).
- Fix: an alarm box that went off always searches at itself (it kept an old search point).
- The README and the welcome screen explain multiplayer in a few lines.
- ROADMAP.md is now a short list.

### Multiplayer, first playable co-op (November 5-6, night)
- **Multiplayer** on the main menu (Achievements moved below it). Nothing goes online until you press it, then a
  "Connecting to online services..." box (Cancel stops it). Its screens are drawn like the rest of the menus:
  - **Host Room** gives your room a four-character code (letters and digits without look-alikes, like DX23) and
    lets you choose co-op or deathmatch, public or private, 2 to 16 players, Classic or Modern for everyone,
    tougher enemies with more players, and friendly fire (off unless you turn it on).
  - **Join Room** takes a code. **Lobby Browser** lists the public rooms (code, host, mode, look, players, ping)
    with a filter over each column and Refresh.
- **Co-op** with the host as the story: his save, his conversations and his mission scripts. Everyone else loads
  the same map and sees his world as it happens - every NPC where it is and doing what it does, doors, flags,
  lights and sounds set off by switches, conversation lines and infolinks (heard where they're said, written in
  the log), and map changes (everyone travels with the host and arrives next to him).
  - Each player is his own JC (or Lay D Denton, when her files are installed) with his own face, animated from how
    he moves, holding his own weapon, and heard when he fires.
  - Enemies fight every player: a guard who sees you shoots you, wherever the host is. Your shots count on the
    host's side, so the guard you hit turns on you, and a kill is everyone's.
  - Loot is your own: every item and every body's pockets are there for each player.
  - Anyone can use doors, switches, keypads and computers (the host's game does it, so it's the same for all);
    only the host can start conversations.
  - A player who dies gets up again near the host after four seconds - with his inventory on Easy and Medium,
    with nothing on Hard and Realistic.
  - Joining players keep their own characters in multiplayer saves (inventory, skills, augmentations), written
    every 30 seconds and before each map change.
  - The host's goals show on everyone's Goals screen; other players' flashlights light where they look, and
    the augmentations they run glow on their bodies. Security cameras and turrets watch for every player.
  - Leaving (Leave Multiplayer on the main menu, or the host closing the room) takes a joiner back to the title.
  - Classic / Modern is the room's choice for everyone (Tab doesn't switch it while playing together), and the
    game doesn't pause behind the menus.
- **Deathmatch, first step**: the same rooms with players able to hurt each other, respawning away from the
  others, and "X killed Y (n kills)" in the log. The original's deathmatch rules and maps are still to come.
- **Safety and speed**: players connect straight to the host when their routers allow it (the lobby helps both
  sides open the way at once), else through the lobby's relay. Every game packet is encrypted and signed end to
  end with keys made fresh for each room (Noise protocol), replays are thrown away, and only the real host can
  answer a joiner, so nobody in between - the lobby included - can read or change the game.
- **Online services**: `dxlobby.exe` (built by `BUILD_LOBBY.bat` into the `online` folder) is the lobby server's
  controller (the in-game Multiplayer > Online Services screen sets which lobby to use): it starts the server in the background, shows the rooms, and can stop, restart or reset it, open
  its log, or start it with Windows. Players reach it at `LobbyServer=<address>:27962` in `launcher.txt` (forward
  port 27962, TCP and UDP, to the PC running it).

### Frame-rate pass from the render profile (November 5, night)
- The renderer's own bookkeeping runs on one thread instead of being split into many tiny jobs, and the game uses
  half the CPU's threads for its workers (2 to 8; Settings > Enhancements > Display: CPU Worker Threads still
  overrides it). In the side-by-side runs on the RTX 3050 PC each was worth 1.5-2 ms a frame in Modern (17.5 ms
  as it was) and about half a millisecond in Classic.
- Character parts that draw nothing (the blank grey / black / pink mask textures some outfits leave in unused
  slots) are no longer drawn: with NPCs on screen, from about 110 see-through draws a frame to about 25.

### Architecture sweep (November 5, night)
- Sound no longer holds the game up: the game used to wait for the audio thread to finish mixing (music, reverb,
  every voice) each time it started, moved or checked a sound, dozens of times a frame. It now queues its changes
  and the mixer picks them up at the start of its next buffer; the mixer itself no longer allocates memory while
  it mixes.
- The game's largest systems (the AI, weapons, frobbing, menus, the inventory and persona screens, computers,
  security devices, the HUD and the player's movement and level building) are split into named steps, so each
  reads as what it does in order. Nothing should play differently.
- Burning: the player's burn timer ticked once for every living NPC on the map each frame, so with many people
  around you burned out sooner and took damage faster, and on a map with no one alive the fire never went out. It
  now ticks once a frame.
- Small allocation cuts in skeletal characters' aiming, menu buttons and frob checks.
- `PROFILE_RENDER_AB.bat` measures four ways of running the renderer side by side (as now, the render schedule on
  its own thread, six worker threads, DirectX 12) for the next performance step.

### Modern defaults and the Steam Deck HUD (November 5, night)
- The Modern look's default mix (the one you get before you've picked your own) no longer turns on HDTP's people
  or the two-attacker rule for combat music.
- On a Steam Deck the HUD, menus, inventory and computers start at Large HUD Scale (Settings > Display), so they
  read at arm's length. A setting you've already chosen is kept.

### CPU pass and the debug menu (November 5, night)
- Procedural textures (the animated water, fire and electricity pictures) are worked out on a background thread
  instead of in the frame: the Classic water picture alone took up to a millisecond each step.
- Skeletal characters: bones are written only when they move, people further away are posed less often (every 2nd
  frame past 10 m, 3rd past 30 m, 4th past 60 m), and coat cloth no longer works out its bone order every frame.
- NPCs only trace whether you can see them when they need to know (for those that wait to be seen before acting),
  and the guns they hold are relit less often as they walk.
- The Insert debug menu scrolls with the mouse wheel and shows a scroll bar; the wheel no longer changes your fly
  speed or belt item while it is open.
- The PgDn debug readout is drawn in the game's own font as part of the HUD, wrapped to the screen.

### Hazards and the quest rig (November 5, evening)
- Pain zones work on every map, not only the training's pool, and switch off the way the original's do: the NSF
  HQ's halon gas stops when the switches are thrown, the airfield's steam vent when its valve is turned and the
  Area 51 fan shaft once the fan is destroyed (they used to hurt forever). The halon gas's glowing clouds clear with
  it, and any switched-off light loses its glow. NPCs standing in a pain zone are hurt too, as
  ScriptedPawn.PainTimer does. Pain zones switched on or off are kept in saves.
- Water currents push you while you swim (the Hong Kong storage pipes lift you, the training's last pool drifts).
- Map exits that name a spot in the next map ("map#spot", and the Ocean Lab's "map.dx #spot") arrive there instead
  of at the start; the Ocean Lab silo exit to Area 51 named its map in a way the loader couldn't read.
- Hanging things sway: lanterns, hanging meat, shop and pool-table lights, chandeliers, traffic lights and clothes
  racks swing when bumped, shot or blown at, and the ones the maps set to drift in the wind drift. Hanging chickens
  and pigs bleed when shot. On the freighter, every blast swings them and rolls the carts.
- Utility carts roll when pushed, as the original's do: a bump sends them along at almost your walking speed for
  two seconds, with their rattle.
- A quest rig for testing the whole game (Debug Mode, the Insert menu): warp to any map with the earlier missions'
  story flags set, complete every goal, set this mission's flags, and write the goals and flags to quest_state.txt.
  `QUESTRUN.bat` loads every map in mission order unattended and writes questrun.log: each map's mission script,
  conversations, pawns, load time, the goals and flags it set by itself, and anything that went wrong.
- A whole-game audit (`QUEST_GAME=<Deus Ex folder> cargo test -p dxview quest_audit -- --nocapture`) checks the
  install against our code: every name in the original mission scripts, every flag an original class sets, flags
  nothing sets, map exits and the portals they name, events nothing receives, placed classes with their own
  script, locked doors with no way through, zone hazards and conversations without their speaker.

### Performance settings and speed-ups (thanks to JohnUzoka, PRs #17-#36)
From his Nintendo Switch port of DX RUST, one change per pull request:
- New Settings > Enhancements > Performance group: Anti-Aliasing, HDR Rendering, Lean Rendering, Lean Updates and an
  FPS Counter (frames a second and frame time, top right). The first two are on and the rest off by default, so the
  picture is as before.
- Lean Rendering leaves out GPU work that adds nothing to the picture: the level shader is compiled per material with
  only what it uses, the dynamic lights are lit the way Unreal 1 did (drawn into a copy of the lightmap where they
  reach, so the level shader walks no lights), the shadow-light walk on meshes only where shadow lights exist, and
  still decorations that share a material are drawn as batches.
- Lean Updates redraws menus, the cursor, conversation windows and the HUD only when they change, keeps hidden HUD
  windows out of the layout and skips critters nobody sees; the InfoLink portrait is a HUD window of its own.
- Open Sea (Visuals, off by default): without Modern Water, the sea runs on to the horizon in the Classic look.
- Faster everywhere: the BSP sweep walks each node with only its part of the sweep, fewer collision checks and copies
  on the main thread, settings read without the lock, sounds and speech decoded off the frame, the death screen's
  save lookup only after saves change, and the WetTexture / WaveTexture water pictures made at an eighth of the cost
  (the same picture to the bit).
- Controller: separate horizontal and vertical look sensitivity, a light push on the stick walks, and either face
  button goes on in a conversation and picks the highlighted choice.
- Mouse look keeps working after Load Game, after Escape skips a line and on the death screen.
- The profiler (DXVIEW_PROF) has more scopes, a UI and modified-asset census and a mirror line.

### macOS (thanks to poltak, PR #5)
- Apple Silicon Macs run the game natively on Metal. `BUILD_MAC.sh` makes `dist/DX RUST.app`.
- The launcher and the game find the Deus Ex folder in the Steam library, in the folder that Steam's
  `download_depot` command writes, and in the usual folders.
- An app bundle keeps settings and saves in Application Support.
- The mouse is released when the game loses focus, and the window keeps its size on a Retina display.
- Upscaling works without temporal antialiasing on macOS, because Metal can't draw the skeletal bodies with its
  motion vectors. Native AA only sharpens there.
- The README walks Mac users through building the app step by step: Apple's command line tools, Rust, the
  source, `BUILD_MAC.sh`, and opening a copied app.

### Classic mode completeness (November 5, afternoon)
- Datacubes, books and newspapers show their text in the original's information window: the game's bitmap font,
  the HUD window background and border, each paragraph on its own, headlines centred, placed between the InfoLink
  and the belt; the crosshair and the frob box hide while you read, and it closes when you look away (#38).
  Readables that hold a DataVault image now give it to you ("Image ... added to DataVault"), and one with nothing to
  read says "There's nothing interesting to read".
- The death prompt and the FPS counter use the game's bitmap font too; no smooth system font is left on screen in
  normal play (our quick key editor on Home is now a Debug Mode tool; Settings > Customize Keys is the original's).
- The key ring turns in the lock and comes back, as the original's does (UseBegin, then UseEnd) (#37).
- The training can't kill you, as in the original (it keeps your head and torso at 10 or more), and feet stepping
  into a pain zone always hurt at once; under water the toxic pool waits until your breath runs out, as the
  original's script does (#39).
- Persona screens have the original's scroll bars (up / down buttons and a draggable thumb) on every scrolling
  pane, the inventory's item description included; the conversation list scrolls on its own, so older
  conversations can be reached.
- The Images screen's notes work: Add Note, click on the picture, type; click a note to edit it, Delete Note
  removes it, Show Notes hides them. Notes are kept in saves.
- Settings > Game: Augmentation Display (show only running augs) and Gore Level (Low: no blood spurts, drops,
  splats or pools) now do what they say.
- Choosing Training or Play Intro with a game running asks first, as the original does.
- Settings > Colors shows the original's sample HUD window in the chosen theme.

### GitHub fixes (November 5)
- A thrown body flies as the original's flat carcass instead of a standing person's tall cylinder, so it lands on
  the training med room's table (and anywhere with a low ceiling) instead of hitting an invisible wall (#40).
- The key ring turns in the lock when you use it on a door, as in the original (#37).
- The info boxes over doors, keypads and items use the game's own bitmap font with its shadow, darkened
  background and the coloured Lock / Door / Bypass strength bars with the pick or tool count on them (#38).
- The toxic pool in the training works as in the original (#39): it only starts to hurt once your swim timer runs
  out, you swim at the original's (walking) pace instead of about three times faster, and the damage display shows
  how much the hazmat suit absorbs (its font was looked up in the wrong package, so the percentage never showed).
- Things you pick up in the training no longer vanish (#11): the "stand here" triggers (the munitions trooper's)
  never reset once you walked out of them, so the training kept taking your inventory away, the hazmat suit too.
  Every trigger the player walks out of now reacts the way the original's do.
- The key ring is highlighted on the belt when it's in your hand (#12).
- Classic water is see-through again (#13): additive water was being drawn solid, hiding the pool floor and its
  lights.
- Carrying a body, a right click on a door or a switch uses it instead of dropping the body (#14).
- Mouse look no longer stops after dying and loading (#16): when the window couldn't take the pointer for a moment,
  it was never asked again until you clicked.
- Modern Water's screen-space reflections are steadier: rays leave the flat surface and the waves only bend the
  picture, so the grey shimmer of stray samples is gone; bright lamps no longer leave white sparks. Both
  reflection modes are a little stronger.

## v0.11.0

The highlights since v0.10.0 (the detailed notes for each day follow):
- **Skeletal characters and ragdolls**: the Machine God team's rebuilt human bodies on a real skeleton (blended
  moves, talking faces, coat cloth, hurt poses, aiming and looking), ragdolls for the dead and knocked out, fluid
  blood that runs down walls, wound marks and blood on your weapon.
- **Remastered lighting**: per-pixel relighting of the walls with relief maps (the Parallax Occlusion addon, read
  from the launcher's Mods page) and highlights; real-time shadows reworked; emissive lamps and screens; modern
  glass.
- **Modern Water rebuilt**: one wave grid round the eye, storms with whitecaps, indoor water done right, and
  screen-space reflections worked out on the graphics card (Planar is still there as an option).
- **New enhancements**: sprinting with stamina, grass and grown trees, upscaling (AMD FSR 1), Combat HUD fade, live
  terminals in the world, a diegetic rifle scope, diegetic healing on the body, item rotation and Pack, optional
  gameplay fixes, a Field of View slider and a frame rate cap.
- **Achievements**: per character, spoilers hidden, endings shared across characters, a main-menu screen.
- **Saves per character**, and a welcome screen for players of the original.
- **Performance**: GPU-driven drawing (bindless materials, multi-draw, GPU culling), a CPU pass and an allocation
  pass - Modern with every mod went from about 41 to 70 fps on a Ryzen 5 3600 + RTX 3050; Classic from 72 to about
  96 fps at default settings.
- **Mods**: one Mod Assets folder for all of them, Helios texture packs, GMDX perks and quality-of-life options,
  Augmentique outfits.
- Many fixes from playtests and GitHub reports (#2, #4, #6, #7, #8), the training courses (the stealth maze's alarm,
  the toxic pool's radiation, the holograms) and Mission 1 among them.

### Training, holograms and a processor pass (November 4)
- The training's stealth maze works as it should: the soldiers run for the alarm when they see you (failing the
  test), and the reset switch at the top starts it over. Unarmed guards now raise the alarm or flee instead of
  ignoring you.
- The holograms at the end of training show their animated effect instead of flat purple.
- The training's toxic swimming pool hurts again: pain zones deal their damage every second (radiation there),
  more the deeper you are in, as in the original.
- The flashlight and vision augs glow softly through JC's glasses instead of shining two cones from his eyes.
- New Water Reflections setting (Enhancements > Visuals): Screen-Space, the default, reflects what is on screen and
  is worked out on the graphics card from the picture already drawn - the processor no longer draws the whole world
  a second time for the water; Planar keeps the old full reflection. The water also bends what lies under it.
- The level's surfaces are kept on the graphics card only (less memory).

### Welcome screen, frame rate cap and fixes (November 3, night)
- A welcome window on the main menu for players of the original: what's new, what to try, what to look out for,
  and a note that Modern with everything on is still a work in progress for performance. OK closes it; Don't Show
  Again keeps it closed.
- New Frame Rate Cap in Settings > Enhancements > Display: Off, 30, 60, 120, 144, 200 or 240 fps.
- Footsteps no longer splash on every step whenever it rains: the splash comes in as the ground gets wet, only in
  the open, and stays quiet on hard floors.
- The GEP gun's lock-on stops beeping during conversations, cut scenes and at computers.
- Pieces of broken boxes are lit like everything else, including by dynamic lights.
- People and objects are lit only on the sides facing a light, as in the original: the clone in the intro's tank has
  his face in shadow again. Spotlights light objects all round as the original does, which brings back the training
  range's wall switches (they had gone black).
- Third-person crouching: JC sinks into the crouch and holds it, then walks in it; Lay D Denton's crouch is deeper and
  leans forward like the male one.
- Security computers: if you hacked in without Advanced Computer skill the turret choice stays locked, as in the
  original, and now says why ("Needs Advanced"); a turret's attack mode is kept in saves.

### Bug reports, item rotation, blood and achievements (November 3, evening)
- Classic lighting matches the original again where it was too bright, as in the training halls: spotlights now
  light only inside their cones (they lit all round like bulbs), and lights marked as flat or cylindrical work as
  the original's do. Thanks to RevengeRip for the report.
- Bodies no longer drop the moment you pick them up (the click that lifted a body could also throw it). Thanks to
  RevengeRip.
- New Field of View slider in Settings > Enhancements > Display (60-130, default 75 as the original). The weapon in
  hand keeps its own view so wide angles never show the ends of the models, and JC's body in first person stands
  back further at wide angles. Thanks to RevengeRip for the suggestion.
- The hacking window's empty box is now a countdown of the time left before the hack is detected; it turns red and
  blinks in the last five seconds.
- Ragdolls: knees and elbows bend the way the limb points instead of twisting, and hips swing less.
- New enhancement, Item Rotation (Interface; in the Modern mix): items can lie turned in the inventory grid - R or
  a right click while dragging turns one, R turns the selected item where it lies - and pickups that only fit
  turned go in turned. A Pack button turns and rearranges everything to leave the most room, and Shift-click puts
  an item in the first free belt slot. With a controller on the inventory and persona screens: LB / RB change
  screens, Y uses or equips the item under the cursor, LT drops it, X turns what you're dragging.
- Fluid Blood: blood on walls runs down in trickles with a bead at the tip, slowing as it goes, following the wall
  and dripping off its edge; wounds are openings rather than stains and keep bleeding, pouring for a while from the
  dead; blood from point-blank shots and melee spatters the weapon in hand.
- Achievements: those that give the story away are blurred with a lock over them until unlocked; the endings (and
  Area 51) count for every character once any character has reached them, so all three can be had over several
  playthroughs; and a new Achievements screen on the main menu shows what's unlocked and by which characters.

### Sprint, Classic water and a GPU pass (November 3, afternoon)
- New enhancement, Sprint and Stamina (Gameplay; in the Modern mix): your old running pace becomes the normal
  pace, and holding Walk (Shift) or clicking the left stick sprints about 45% faster. Sprinting uses stamina,
  shown as a bar on the right of the body display, opposite the bioenergy bar (the breath bar takes its place
  under water). It comes back slowly once you stop; candy bars, soy food and soda top it up. No sprinting while
  crouched, carrying something, swimming or in the air; crouching keeps its pace. Run it dry and you're winded
  for a while.
- Classic water moves again: the harbour's water picture was only ever drawn on its first frame, and its ripples
  were too weak to see.
- Augmentique outfit boxes open from every side (from some angles they said you couldn't lift them).
- GPU pass: ambient occlusion, bloom and anti-aliasing cost less (ambient occlusion was the most expensive
  single pass of a Modern frame), clouds skip the work where there's no cloud, relief walls use fewer depth
  layers, and the grass only draws the blades in use (it ran every blade's vertices every frame).

### Playtest fixes (November 3, morning)
- Gunther's cell window really is clear now: frosted glass picked up the level's per-surface light data as a colour
  and drew solid white. The frost itself is fainter on panes that are bright all over.
- JC is back in third-person conversations with Skeletal Characters (he had vanished, so Paul talked to thin air).
- Achievement popups show again after a map change (they unlocked but never appeared after the first map).
- The ATM screen is a little taller and covers the blue screen under it.
- Smoother cut scenes and conversation camera moves: reflections are no longer switched off and back on during a
  scene (each time one came back on the whole level was re-filed for drawing, a hitch in the middle of a pan).
  hitch.log now records the frame times of every cut scene and conversation.

### Characters, achievements test and playtest fixes (November 3, overnight)
- Each new character (named on the New Game screen) keeps its own saves, quick save, five autosaves and
  achievements. The load screen lists every character under a heading of their own that opens and closes like the
  Enhancements groups; the in-game save screen shows only the character you're playing, so nobody else's saves
  can be overwritten. Saves made before this are listed together as "(earlier saves)".
- An achievement test run checks that everything each of the fifty achievements waits for exists in the game and
  that every one can unlock. It found No Thanks, Mean Joe waiting on a misspelt flag (never set): fixed.
- Animated screens and monitors (the med lab's heart monitors, news and observation screens, TV noise) animate
  again, with or without New Vision.
- Gunther's cell glass (and other glass under bloom) no longer glows blinding white.
- Modern Water: indoor water - the pool under Castle Clinton, the subway's - was drawn black; it now shows its
  surface, lit by the room's light.
- The ATM's screen fills its recess; computer screens sit in their monitor even when the terminal settled onto its
  desk or another model replaces it.
- Things resting on a moving part ride it: the items on the shelves of Paul's swinging closet walls.
- Outfit boxes drop to the floor.
- Battery Park: the blue laser in the subway switches off once the hostages are out or the terrorists are dead;
  with the Ambrosia tagged, Anna Navarre waits out front of Castle Clinton instead of wherever the fight left her.
- Liberty Island: once the statue is cleared, every turret still standing stands down.
- JC wears the same face in third-person conversations as in play (Skeletal Characters).
- The first-person body no longer vanishes for a while after the third-person camera.


### Deep optimization and clean-up pass (November 2, night)
- Measured on an RTX 3050 / Ryzen 5 3600 with every mod: Modern about 17.5 -> 16.5 ms a frame, Classic 11.5 -> 10.4 ms
  (96 fps); every part of the frame got shorter.
- Frame rate: effect sprites (smoke, fire, rings, bubbles, muzzle flashes, gas clouds) share one material per
  picture and fade by swapping between its steps, so nothing is re-prepared for the GPU every frame; bullet holes,
  blood splats and wounds share their decal materials and the one quad (they batch into single draws); particle
  generators (faucets, drips, steam, sparks) draw as one mesh each instead of one entity per particle; tracers,
  shock rings, sparks and water rings reuse one built mesh instead of allocating a new one per shot; shell
  casings, fragments and other loose objects stop being relit and moved once at rest; animated textures step only
  while something on screen shows them; the water reflection renders only while a water sheet is in view; the
  electricity bolts, blob shadows, coronas and light halos rewrite their meshes in place and only when they changed;
  the fog's drifting density is refilled at most 20 times a second and only near you; the grass material no longer
  changes every frame; hidden menus (spawn menu, key editor) are out of the UI layout; a hundred-odd places that
  wrote the same visibility, node or transform every frame (forcing Bevy to re-propagate whole subtrees) now write
  only on change; the shadow light layering, splash checks, conversation line-of-sight, coronas' sight traces, the
  decoration relighting and the mesh-actor weapon models skip the work when nothing moved; settings read in
  per-pawn code are cached per call site; several per-frame string copies (NPC weapon stats, ammo names, HUD
  texture keys, sound ambients, key dedup) are gone.
- Clean-up: dead code and unread fields removed (old tessellated water, HUD text leftovers, unused struct fields),
  two latent bugs fixed (the spy drone's state and the skeletal body table survived map changes), the clippy
  backlog taken down from ~390 warnings to a few dozen, `Level::level_info()` / `mission_number()` replace nine
  copies of the same scan, `uinode` / `sprite` helper modules.

### Live terminals, controller layout, ladders and playtest fixes (November 2, evening)
- Diegetic Screens: computers are now used like a live machine. The view stays at your own field of view with the
  monitor filling most of it and the room still around it; the mouse moves the terminal's own cursor, which stays
  on the monitor; the terminal shows a desktop (wallpaper, task bar with the user and a clock, status line). Step
  away with Escape, right click or a walk key. Idle terminals near you show a live standby screen.
- Controller Layout: a picture of the pad with what every button does (Settings > Enhancements > Controller), shown
  once on Liberty Island the first time you play with a controller.
- Ladders (Grab Ladders on): looking at a ladder shows "Climb Ladder" with the key or button; use it to take hold.
- Conversations with many choices (Gunther's weapon request) show every choice.
- Newspapers and other flat two-sided items are no longer black.
- The riot prod glows in your hand (Emissive Surfaces).
- The helicopter outside UNATCO HQ no longer repeats its take-off; throwing things near friendly people no longer
  sends them running to investigate (Manderley left his office).
- New Vision / HD monitors and screens animate again; ladders and vent grates line up with Relief Maps on, and
  guards see through grate vents.
- Battery Park: the grey slab in front of the harbour wall is gone (the mist there now thins out as it should);
  no more ring pattern in the clouds overhead.
- Grate and chain-link vents are see-through again: you can look between the bars into the duct behind (a solid
  face hidden in each vent cover's brush closed it off).
- JC no longer turns black in a mirror when standing close to it (people and objects against a wall are lit right).

### Faster loading and frame rate, water crests, glass, hostages (November 2, afternoon)
- Frame rate: water reflections draw the level, the sky and JC but not every decoration and person (the biggest single
  cost of the Modern look); reflections and the light shafts are cheaper; ragdolls are capped at six at once near you,
  so finishing Liberty Island (every terrorist goes down at once) no longer drops to a few frames a second; mirrors
  render at a lower resolution.
- Loading: textures and relief maps are prepared on all CPU cores, grass is laid out in the background and the
  conversations are read once while the menu is up instead of on every map. With New Vision, Battery Park's relief
  maps alone took seconds.
- Water: the waves are one smooth surface round you instead of many separate water faces, so no seams open between
  them; out at a distance the swell eases off so wave crests no longer stand up as rows of pale triangles.
- UNATCO HQ doors have their glass windows again (a solid face was drawn over each pane), and Modern Glass
  (Settings > Enhancements > Visuals, on in Modern) shows panes as frosted glass instead of a faint smear.
- Battery Park subway: the rescued hostages can be talked to (cowering people could never start a conversation).
- Third person: JC's glasses stay on his face. First person: the coat keeps out of your legs.
- Diegetic Scope: the rifle's own lens no longer cuts in front of the scope picture.
- Diegetic ATMs show their screen only in the machine's screen; diegetic computers hide their see-through panels so
  the screen is readable.
- New Vision textures keep their see-through parts: ladders and vent grates are no longer filled in black, and guards
  can see you through chain-link vents.
- Battery Park: the blue light at the start is no longer blinding. Burning barrels have flames, sparks and a smoke
  column (Enhanced Effects).
- Achievements: Rescue the Lady unlocks as soon as the statue is cleared; unlock notices wait until a map has loaded.
- Out-of-ammo troops with knives who can't reach their target stop standing there and take cover.

### Bone bodies, trees, glowing weapons, far grass (November 2)
- Skeletal people: the arms and chest take an aimed pose over the legs while running or walking in a fight and turn
  toward the target; heads turn to whoever is speaking in a conversation; strafing to the right plays a right
  strafe (it was always the left one); footsteps come when a foot actually comes down; a melee blow lands at the
  fastest point of the swing.
- Coats no longer shake or jerk (the coat fought the legs where the animation itself puts it inside them, and high
  frame rates skipped simulation steps), in first and third person.
- Trees: trunks bend, flare at the foot and are knobbly instead of straight poles; crowns are a few clumps of leaves
  instead of one ball, smaller leaf clusters; each tree is drawn in where a wall, pole or lamp stands close so it no
  longer cuts into what's round it.
- Grass: a second, sparse layer of wider grass carries on beyond the full grass (out to 58 m on High, 34 m on Low)
  and fades in as the near blades thin out, so the lawn no longer ends in a line you can see.
- Glowing weapons and items: with Glow And Bloom, the Dragon's Tooth blade, the riot prod's and EMP grenade's arcs,
  the plasma rifle's coils and the ambrosia vial glow; the Dragon's Tooth lights its surroundings while in hand, as in
  the original.
- Material Properties (Settings > Enhancements > Visuals, on in Modern): the weapon or item in your hands catches the
  light by its material - gun metal shines, plastic less, gloves hardly.
- Diegetic Scope: HDTP's rifle no longer draws its blue lens cap over the live scope picture.
- First-person body: no blob shadow under JC while it's on.
- Enhancements menu: a description too long for its box scrolls slowly to the end and starts over.
- Controller: D-pad snap-to works on the Achievements screen.
- Linux: starting in fullscreen no longer crashes when the window opens before the monitor is known (it opens
  windowed and switches to fullscreen a moment later).

### Mods folder, optional fixes, healing by body part (November 2)
- One folder for all your mods: on the launcher's Mods page, Mod Assets Folder... takes a folder holding each mod in
  its own folder (Lay D Denton, HDTP, New Vision, Helios, the Parallax Occlusion addon, Augmentique, Visible
  Attachments, GMDX: Augmented Edition and its Precipitation) and sets them all up.
- Optional Fixes (Fixes, on in Modern): misnamed mission flags
  (the Hong Kong ROM, the ship breach, the Vandenberg hazlab troops, Aimee's goal, the Karkian tank, Jock in Area 51),
  the ATM accepting any account number with the first account's PIN, EMP'd robots still attacked, bot screens
  staying open after the bot is destroyed, the laser left on in conversations, the riot prod breaking crates, people
  set alight dying "unconscious", barks under water, leather chair and couch colours, and more.
- Bigger changes as separate options (all off): Unconscious Bodies Can Die, Using Things Makes Noise,
  People Mind A Pointed Gun, Thermoptic Camo Fools Machines, Wounded Legs Slow People, Stronger Gunther And Simons,
  Long-Burning Flares.
- Diegetic Healing: with a medkit in hand, hold Alt (controller: LT) to bring up your body; move the little medkit
  over a part and click (A) to treat it - one medkit per use, without opening the inventory.
- Aug glows: each running augmentation glows in its own colour; vision augs shine from the eyes. Healing sends green
  leaves drifting up from the treated part.
- Third person: weapons stay the right way up while aiming and moving; leaning bends the body instead of sliding it.
- The rifle's diegetic scope follows the gun (recoil, sway, idle animations) and fits its eyepiece, HDTP's too.
- Storm water no longer tears open into flat triangles; coats swing more naturally; ragdolls can't pass through
  walls, doors or furniture.

### Upscaling, shadows, grass and trees (November 2)
- Upscaling (Settings > Enhancements > Display): Off, Native AA (temporal antialiasing at full resolution plus a light
  sharpen), and Quality / Balanced / Performance / Ultra Performance, which draw the world at 1/1.5, 1/1.7, 1/2 or
  1/3 the window's size, antialias it temporally and upscale it with AMD FidelityFX Super Resolution 1's
  edge-adaptive filter (EASU, ported to WGSL) and RCAS sharpening. The weapon, HUD and menus stay at full resolution.
- Real-time shadows reworked: shadow lights are chosen from all around you (not just ahead), lights on your own
  floor count most, a light already shown holds its place, and each fades in and out by its rank instead of popping.
  Every model casts from one light only (the one that lights it most), so people no longer drag three shadows. A
  shadow only takes away light the map's own lighting gave that spot, and overlapping lights share it out, so
  shadows are never darker than the light they block. People now receive shadows too (from other people and
  objects, and their own arms).
- The flashlight cone is a plain cone worked out in the shaders - a hot spot with a dim spill round it - with no
  shadow map (no acne on walls beside you, one less shadow pass).
- 3D Grass (Visuals: Off / Low / High): blades grow out of the lawns on the GPU, lit by the ground's own light map,
  swaying in travelling gusts and pushed aside by whoever walks through. Grass grows on the textures
  SecondRevision chose (the clean, light and dark green lawns and the natural grass).
- Grown Trees (Visuals): the parks' flat card trees and bushes are replaced with grown ones - space-colonisation
  branches, bark, clusters of leaves - four variants of each kind per map, at the original's size and place, lit by
  the map's lights, swaying in the wind and casting shadows. The original's collision is kept.
- Glowing Surfaces now also light their surroundings: augmentation canisters, bio cells, computer and ATM screens
  and keypads give off a small light of their own colour.
- With Glow And Bloom, coronas feed the bloom (a hot core at each lamp that the bloom spreads).
- Combat HUD (Interface): out of combat the crosshair and the status displays fade away; they return at once in a
  fight, when aiming down the sights or at an enemy, firing, hurt, badly hurt or changing weapons.
- With New Vision's textures on, SecondRevision's height maps for them (if installed) give their walls relief.
- Classic mode: detail textures (Display: the original renderers' close-up detail pass); zone reverb (the zones'
  own echo settings, when the modern reverb is off); zone ambient light on walls and people; animated water, wave
  and ice textures (WetTexture / WaveTexture drop simulations) instead of our swell and ripples on classic water.
- Fish swim the way they face again, and the crosshair turns green over birds and fish.

### Playtest fixes (November 1, night)
- Maps no longer pop in surface by surface: after a load the screen stays black with "LOADING" (game time and cut
  scenes held) until the new map's shaders have compiled, at most 6 seconds. The intro's first room appears whole.
- Cut scenes take no game input: the pad's flashlight, belt and weapon buttons did things during the intro. The
  intro's end now says "Press A, Menu or RT to continue" with a pad (the pad's own names) and "Press Enter or Fire
  to continue" otherwise, and follows whichever was used last.
- Bob Page's line over JC in the clone tank is no longer near silent: cut scene speech always plays through the
  player (Sound Occlusion muffled it behind the tank's glass).
- No more free copy of an item: whatever is in hand must still be in the inventory, so using up a stack from the
  inventory screen, or the training course taking your things away, also takes it out of your hand.
- Flashlight cone: the narrower haze beam inside it (a second, inner corona against far ground) is gone; the cone
  alone lights the way.
- Security bots stay near where a fight starts (within their home extent) instead of chasing across the island;
  pawns with bDefendHome keep every combat move at home, as the original does.
- Smarter AI: an enemy glimpsed and lost for a moment no longer restarts the pawn's reaction time, which could leave
  it staring at you without ever firing.
- Wounds sit on the body: they're placed where the shot's line meets the limb (it was the collision cylinder, up to
  a foot out).
- Coats: no cloth on seated people (it fought the chair); otherwise the coat runs on a softer spring in fixed small
  steps, trails the body's motion and settles back, with a soft limit instead of a hard stop and a light breeze -
  it flows instead of jerking.
- Ragdolls: knees and elbows are hinges that bend only the way they should, twists are tighter and the body is
  damped more, so limbs no longer twist into broken shapes; the shot carries the whole body, hits above the hips
  topple it away from the shooter and leg hits sweep the legs.
- Modern Water: the water's colour no longer uses the lightmap, whose per-surface blocks showed as blue-grey angular
  patches and seams; lamps still show in the reflection and as glints.
- Codes From Notes: a keypad used in the world shows "Tab: code from notes" (pad: Y) at the bottom of the screen;
  computer logins found in the notes are now offered the same way ("Tab: log in from notes" under the fields)
  instead of being filled in silently.
- Diegetic Scope: the sniper rifle stays in view and you look through its own scope - the lens sits in the
  eyepiece found on the model (original and HDTP), with a glass sheen, a cool tint and a colour fringe at its edge.

### Playtest fixes (November 1, evening)
- First-person body: it now stands back as far as the pose needs, so the cut chest is never in view, looking straight
  down or walking, running and aiming (those poses lean the chest forward); looking down you see your legs and feet.
- Weapons held by the rebuilt characters sit right again: their weapon triangle is turned against the original
  mesh's (JC and many NPCs held their guns upside down or sideways).
- Blinking slides the eyelid's picture up to the crease instead of stretching what's under it (Paul's eyeball
  stretched over his eye).
- Relief maps: parallax depth now matches each texture's size (a fixed depth was up to 36 units deep on large
  textures, so bricks slid and smeared); more layers.
- The flashlight no longer puts two orange balls in front of you: the aug glows only go on the parts of a body that
  are drawn (the first-person body has no head), and each body's glows only show with that body.
- Third person: aiming while looking down no longer drops the camera onto JC's head.
- Code: the player's shots, melee blows, lock-on and view-model posing / lighting are separate functions now
  (weapon_system 1,300 -> under 900 lines); text fields place the caret without building strings.

### Playtest fixes (November 1)
- Paul runs to you on the dock again: when re-planning his way he kept picking the nearest path point even when it
  was behind him, so he ran back and forth; and a straight line through the dock's row of BlockMonsters (which stop
  every pawn but the player) counted as clear, so he ran on the spot against it. Pawns now take the path point that
  leads toward where they're going, and never plan a straight line through a BlockMonsters.
- Water reflections no longer show trees and people through walls: a reflection camera switched off and on again
  lost the level's walls (they're culled on the GPU and Bevy only hands them to a camera once). The level's surfaces
  are now handed to every camera again whenever one comes on, and water reflects every frame.
- Stormy water: in rain the sea gets a long storm swell, rougher short waves and whitecaps, and the surface moves up
  to three and a half times as far; water sheets no longer open cracks where two of the map's water surfaces meet
  (seams are mended across all of them, and the dark backing sits deeper, under a storm's troughs).
- The open sea only goes where the map's edge is open water, and only on maps that have sea; the 3D skyline is only
  built from the map's own skyline photos (no stand-in towers elsewhere); maps that only see the sky through windows
  get no volumetric clouds.
- First-person body: stands further back and higher, keeps the chest, and is drawn from the outside only, so the
  opening at the cut is out of view when you look down.
- Aim down the sights now lines up on the original weapon models too (the barrel's tip is put under the crosshair);
  HDTP models keep their own alignment.
- Diegetic Scope (Settings > Enhancements, on in Modern): looking through a rifle scope is a live lens in front of
  the eye with a reticle and the scope's tube, the world still around it, instead of a black screen.
- Smoother animation: the first-person weapon eases into each new animation (a swing, a shot, a fidget) instead of
  snapping to it, and the rebuilt characters blend between moves over a quarter of a second.
- Rain no longer hitches when you walk into new ground or climb into a new height band: where drops land is worked
  out a few hundred spots at a time.
- A frame-time log for hitches: frames much slower than the running average are written to hitch.log with the
  slowest parts of that frame.
- The AI code: a pawn's shot is now a few plain functions (start, ammo, one traced slug), and door handling, orders
  and animal startles left the per-pawn loop.

### Remastered lighting (enhancements, on in Modern)
- Remastered Lighting: every wall and floor relit per pixel by its strongest lamps, with real falloff and shape,
  keeping the original's baked shadows.
- Relief Maps: normal and parallax maps - the Parallax Occlusion Mapping addon's (shipped with the release; only its
  normal / height maps are read, so it sits beside Helios and New Vision), generated ones for brick, stone, wood,
  tiles, grates and metal elsewhere.
- Material Highlights: metal, glass, tiles and polished floors catch the light.
- Glowing Surfaces: light fittings, screens and signs glow past white, with Bloom's halo.

### Faster
- About 30 to 47 fps on an RTX 3050 in Modern: real-time shadows render one view per light instead of six (and
  only for lights with someone in them), rain is built on the GPU, water reflections re-render every other frame.
- A CPU performance pass after a report of poor frame rates on a Xeon E5-2680 v4 with an RTX 2070. The GPU was never
  the limit: the game's main thread and Bevy's render thread were, so a CPU with slower cores dropped under 60 fps
  and VSync then halved it to 30. Measured at default settings on a Ryzen 5 3600 with VSync off: the game's main
  thread went from 13.9 ms of work a frame to 7.9 ms, Bevy's render thread from about 12 ms to 9.4 ms, and the frame
  from 13.8 ms (72 fps, already with the first two fixes below) to 10.2 ms (98 fps).
  - Every collision test (AI movement, sight lines, bullets, physics) now skips the cylinders and doors it can't
    reach before doing any real maths: the AI costs a third of what it did.
  - The ragdoll physics engine sleeps while no ragdoll is falling (it ran a full step every frame, Ragdolls on or off).
  - The open sea and the water surfaces were having their bounds recomputed every frame (1.6 million vertices),
    because their materials animate; level surfaces' bounds are now worked out once.
  - The sky room is drawn by the world camera (scaled out past the map) instead of a camera of its own: one whole
    camera's work less on the render thread.
  - The world camera's depth pre-pass only runs once Modern Water has been on (it's what reads it).
  - Fewer, better-used threads: on CPUs with many cores (workstation Xeons, Threadrippers, dual-socket boards) the
    worker pool stops at 10 threads instead of spreading each frame's small jobs over every core; a new setting
    (Settings > Enhancements > Display: CPU Worker Threads) overrides it. The render passes no longer flood the
    worker pool.
  - Bevy features the game doesn't use (its gamepad polling, animation and picking systems) are switched off.
  - The release build is optimised as one whole program.
- A GPU-driven drawing pass, so the processor hands the graphics card whole batches instead of one draw at a time.
  Modern with every option and mod on a Ryzen 5 3600 + RTX 3050: about 1,000 draw calls a frame down to about 250,
  and 24 ms (41 fps) down to about 14 ms (70 fps); Classic from about 12 ms (82 fps) to 11 ms (92 fps).
  - The world's surfaces and the rebuilt characters' materials are bindless: hundreds of textures share a few bind
    groups, so the GPU draws them in a handful of multi-draw calls (it was one draw call per texture, per camera).
  - The level's surfaces are culled by the GPU (it tests each one against the view before drawing) instead of on the
    main thread, and stay filed in the render thread's draw lists instead of being re-filed as the camera turns.
  - Rain falls on the GPU: each drop and splash is written once, and the shader moves it on the GPU's own clock.
    The CPU spawns a batch five times a second instead of moving 11,000 drops and uploading them every frame.
  - Water waves and panning textures run on the GPU's clock too; their materials no longer change every frame (each
    change made the render thread prepare the material again). Character lighting, the clouds and the skyline's
    beacons only touch their materials when something actually changed.
  - All the blob shadows under people are one mesh (they were fifty-odd separate transparent draws per camera).
  - Only the head of a rebuilt character carries its face shapes.
  - Avian no longer re-propagates every transform in the world before each physics step while no ragdoll is
    falling, and the first-person body takes its pose from JC's mirror body instead of sampling it a second time.

- A code-health and allocation pass. The game now uses mimalloc (a fast multi-threaded allocator) and profile
  runs count heap allocations per frame and per system. The game's own systems made about 6,000 allocations a frame
  with HDTP installed (a few hundred without); the worst offenders were real waste and are gone:
  - JC's body mesh was worked out every frame by the mirror and first-person bodies, each time copying HDTP's whole
    class-override list (thousands of entries) - about 5,400 allocations and a lot of copying a frame. It's now
    cached and looked up in place.
  - The NPC update rebuilt its snapshot of every pawn (names, alliances) every frame: it's now one buffer kept
    between frames and updated in place; IsA class checks, actor tags, the session (difficulty, skin) and lowercase
    name tests no longer make copies of strings.
  - Triggers, the HUD (it hashed formatted text of the whole item belt every frame), achievements, sound (held
    loops), dynamic lights, fire textures, conversations, impacts and blood no longer rebuild lists, hash sets or
    class defaults every frame; cross-system queues reuse their buffers.
  - Character animation looks up its clip only when the sequence changes (it built two or three strings per body
    per frame), and the weapon frame and coat cloth reuse their bone matrices and cached bone indices.
  - Poison and bleeding moved out of the NPC update into their own component and system (with tests), a first step
    in splitting up the NPC component.
  - The NPC update is broken up: it was one function of about 3,200 lines nested up to 16 levels deep; damage
    handling (with dying and being hurt apart), sight, hearing, first-frame setup and the Attacking, firing, Fleeing, Alerting and Burning states are
    now their own functions with explicit inputs (the update itself is about 1,500 lines, nested at most 8 deep).
    Line-of-sight and alliance checks are one shared `Senses` type instead of closures repeated in each part.
  - Unused code removed and compiler warnings down from 65 to 19.

### Launcher
- Mods page: a Parallax Maps row to point the game at the Parallax Occlusion Mapping addon's folder (turn it on or
  off like the other mods); without it the game looks in the release's relief folder and the game's Textures folder.

### Memory
- Spoken lines no longer pile up: every line heard stayed decoded for the rest of the session (hundreds of megabytes
  over a playthrough); speech now keeps to 128 MB, dropping the oldest lines.
- A map's textures are no longer kept in main memory once they're on the graphics card (tens of megabytes a map,
  far more with HD texture packs).

### Bodies (enhancements, on in Modern)
- Skeletal Characters: the Machine God team's rebuilt human bodies on a real skeleton, in the original skins, with
  blended moves and a face that lip-syncs, blinks and glances. JC's mirror and third-person body too.
- Ragdolls (Avian physics): the killed and knocked out go limp at once, pushed by the hit and carried by their run.
- Fluid Blood: droplets that fly and splatter, blood running down walls, pools spreading under the dead, bloodier gibs.
- Wounds on bodies, hurt poses (hanging arms, limps), coat cloth.
- First-person body (waist and legs, as Half-Life mods show it), diegetic healing (treat the limb you look at with a medkit; elsewhere it treats the head),
  aug glows on JC's body and a healing glow.
- JC dies as a ragdoll too. Helios repaints and Augmentique outfits (JC, Lay D, the people they dress) carry over to
  the rebuilt bodies; HDTP's people are off while Skeletal Characters is on, so JC keeps his rebuilt body.

### Fixed
- Linux (Wayland): full screen at start-up crashed with "Unable to get monitor" (GitHub #4); full screen is
  borderless on the first monitor there.
- Falling through the world after loading a save made while crouched (GitHub #2): the crouched position was lowered
  a second time on load, putting JC's feet under the floor.
- Black triangles all over the level with real-time shadows: surfaces outside a shadow light's cone read its
  shadow map anyway.
- Rebuilt characters that stood frozen, unlit and black (a body missed for one frame stayed unposed); they are now
  posed and lit whenever near.
- Black sunglasses on people who wear none (the hidden glasses slot was being lit).
- Coat tails whipping and flipping: they now ripple, damped and held close to the animation.
- Rain splashing under the dock roof when the wind slanted the drops in.
- JC's skeletal, ragdoll and first-person bodies missing with HDTP or Augmentique installed.
- Rebuilt characters never animated or lip-synced: every sequence lookup found the mesh's "All" sequence, looping
  moves froze after one pass, and the bodies were packed without their face shapes (Blender writes them as sparse
  glTF data, which the packer read as zeros). Faces now blink, glance and lip-sync; standing people's faces are
  re-sent to the GPU so the shapes show.
- Placed bodies (the one with the pepper spray) stood in a black T-pose: carcass meshes keep their own lying pose.
- First-person body: no more black outlines or the inside of the coat in view.
- Rebuilt characters darker than the originals (only 8 lights reached them; now 16 and an even fill for the rest).

### Removed
- Wet Bodies (everyone came out shiny and smooth).

## v0.10.0

Everything new since v0.9.0. Every change to the original game is still an option in *Settings > Enhancements*,
off unless you switch it on (or press Tab for Modern).

### Classic / Modern switch
- Press **Tab** in play to switch between the original look and a modern one, with a full-screen wipe. Modern turns
  on every enhancement at once; going back to Classic remembers your own Modern mix.
- The visual mods (HDTP, New Vision, Helios, Visible Attachments) switch with it, reloading the map in place.
- The switch is quicker, and shows the blue LOADING while it works.

### A modern look (enhancements)
- Real-time shadows from the map's own lights, ambient occlusion, soft shadows, bloom on lights and screens.
- Rain (with the Precipitation mod), with splashes, ripples, footstep splashes and rain kept out from under roofs.
- Storms: volumetric night clouds, lightning bolts that light the clouds, walls and sky, and thunder.
- Modern water: waves, reflections, depth and an open sea out to the horizon.
- Photographic city skyline, light halos, modern coronas, local fog, rolling mist and light shafts.
- Modern night vision and thermal views.
- Enhanced effects: particle impacts, explosions, muzzle smoke, sparks, barrel smoke, bullet holes and tracers.
- Helios texture packs (characters, items, world), with blink fixes for the repainted faces.

### Modern play (enhancements)
- Modern Aiming: aim sways inside the accuracy cone, the crosshair and gun follow it, and aim down the sights on
  guns. Untrained hands sway widely, masters hold steady, and standing still draws the aim in.
- Third person: free orbit or over-the-shoulder camera, with JC's full set of moves.
- Mantling, carried objects as cover, ladder grabbing.
- Elements: shocks spread through water, fire spreads between people, water puts it out.
- Smarter AI from GMDX: sharper guards, quick reflexes, suppressive fire, guards who call out and check lights
  going out and doors opening. Optional alert markers over their heads.
- Terminals in the world: computers, ATMs, security consoles and keypads are used on their own screens.
- Bullet penetration, melee arcs, thrown-object noise, body alarms, persistent debris, inertia and smooth leaning.
- GMDX perks with their effects, GMDX fixes and quality-of-life options.
- Better audio: smoother mixing, sound through walls, room reverb and a distant soundscape.

### Achievements
- Fifty achievements, with their own persona page and an unlock notice in play.

### Mods
- Augmentique outfits and weapon skins, Visible Attachments, GMDX: Augmented Edition, Helios and Precipitation join
  Lay D Denton, HDTP and New Vision.

### Controller and interface
- Dialogue hotkeys and keypad codes from notes on the pad. X grabs ladders.
- HUD Scale sizes the menus, inventory and computer screens too.
- V-Sync option, credits easter eggs, a searchable and grouped Enhancements list, Discord Rich Presence.
- The persona screens' nav bar scrolls when Outfits and Achievements are both there; Left / Right switch screens.

### Fixes
- Turrets fire again. NPCs open doors (locked ones too, as in the original) and wait for them.
- Datacubes add their text to your notes.
- Mirrors keep reflecting when you look straight down at them.
- Faster loading; vertex explosions on dense models fixed.
- The intro: the camera keeps the original framing (it ran at a 149-degree field of view from the street scene on),
  the clone tank is lit and drawn as in the original, the female clone holds still, and the intro ends with
  "Press Enter to continue" instead of hanging.
- Mesh lighting is one-sided as in the original, and special lights no longer light characters.
- Rain splashes no longer show through roofs. Water reflections stay put in third person.
- Music is quieter at low settings and steps back under speech.
- The intro no longer awards mission achievements.
