//! Frobbing (the "use" key) and picking items up into the inventory, plus the item belt on the HUD.

use crate::actors::Deco;
use crate::movers::{self, HudMessage, Movers};
use crate::{FlyCam, LevelRes, Player, SkyCam};
use bevy::{
    asset::RenderAssetUsages,
    image::{ImageSampler, ImageSamplerDescriptor},
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
};
use dx_level::bevy_to_ue;
use glam::DVec3;
use imsim_core::inventory::{Inventory, ItemDef, ItemKind};
use std::collections::HashMap;
use std::path::PathBuf;
use unreal_pkg::props::{find, Property, Value};

#[derive(Resource)]
pub struct GameRoot(pub PathBuf);

/// Set when the player presses use (or a test asks for it).
#[derive(Resource, Default)]
pub struct FrobRequest(pub bool);

#[derive(Resource, Default)]
pub struct PlayerInventory(pub Inventory);

/// A placed inventory item that can be picked up.
#[derive(Component)]
pub struct PickupItem {
    /// The placed actor it came from (None for items spawned at runtime, e.g. crate contents).
    pub actor: Option<usize>,
    pub class: String,
    pub props: std::sync::Arc<Vec<Property>>,
}

/// Loose items to take out of the zones with these Tags (a script's sewer flush), and what was taken:
/// (class, amount - credits, ammo rounds, copies, or a weapon's loaded rounds).
static FLUSH_ASK: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
static FLUSHED: std::sync::Mutex<Option<Vec<(String, i32)>>> = std::sync::Mutex::new(None);

pub fn flush_zones(tags: &[&str]) {
    if let Ok(mut q) = FLUSH_ASK.lock() {
        q.extend(tags.iter().map(|t| t.to_string()));
    }
}

/// The result of the last flush (once).
pub fn take_flushed() -> Option<Vec<(String, i32)>> {
    FLUSHED.lock().ok().and_then(|mut f| f.take())
}

pub fn flush_system(
    mut commands: Commands,
    level: Res<crate::LevelRes>,
    items: Query<(Entity, &PickupItem, &GlobalTransform)>,
) {
    let ask: Vec<String> = FLUSH_ASK.lock().map(|mut q| std::mem::take(&mut *q)).unwrap_or_default();
    if ask.is_empty() {
        return;
    }
    let lvl = &level.0;
    let mut got = Vec::new();
    for (e, it, gt) in &items {
        let u = dx_level::bevy_to_ue(gt.translation().to_array());
        let tag = crate::zones::zone_tag(lvl, DVec3::new(u[0] as f64, u[1] as f64, u[2] as f64));
        if !ask.iter().any(|t| t.eq_ignore_ascii_case(&tag)) {
            continue;
        }
        let p = &it.props;
        let n = i(p, "numCredits").or_else(|| i(p, "AmmoAmount")).or_else(|| i(p, "NumCopies")).or_else(|| i(p, "PickupAmmoCount")).unwrap_or(1).max(1);
        got.push((it.class.clone(), n));
        commands.entity(e).try_despawn();
    }
    if let Ok(mut f) = FLUSHED.lock() {
        *f = Some(got);
    }
}

fn s(p: &[Property], n: &str) -> String {
    match find(p, n) {
        Some(Value::Str(v)) => v.clone(),
        _ => String::new(),
    }
}
fn i(p: &[Property], n: &str) -> Option<i32> {
    match find(p, n) {
        Some(Value::Int(v)) => Some(*v),
        _ => None,
    }
}
fn path(p: &[Property], n: &str) -> Option<String> {
    match find(p, n) {
        Some(Value::Path(v)) if v != "None" => Some(v.clone()),
        _ => None,
    }
}

/// Describe a placed item from its effective properties.
/// The original's ammo for thrown weapons was never given a name ("DEFAULT AMMO NAME - REPORT THIS AS A BUG": it was
/// never meant to be shown), and a second LAM is taken as ammo: it goes by its weapon's name instead (GitHub #82).
pub fn display_name(classes: &mut unreal_pkg::classes::ClassDb, class: &str) -> String {
    let name = s(&classes.defaults(class), "ItemName");
    if !unnamed(&name) {
        return name;
    }
    let weapon = class.strip_prefix("Ammo").map(|r| format!("Weapon{r}"));
    let of = weapon.map(|w| s(&classes.defaults(&w), "ItemName")).unwrap_or_default();
    if unnamed(&of) { class.trim_start_matches("Ammo").to_string() } else { of }
}

fn unnamed(name: &str) -> bool {
    name.trim().is_empty() || name.starts_with("DEFAULT AMMO NAME")
}

pub fn item_def(class: &str, p: &[Property]) -> ItemDef {
    let kind = if let Some(n) = i(p, "numCredits") {
        ItemKind::Credits {
            amount: n.max(0) as u32,
        }
    } else if let Some(n) = i(p, "AmmoAmount") {
        ItemKind::Ammo {
            amount: n.max(0) as u32,
        }
    } else if find(p, "AmmoName").is_some() {
        ItemKind::Weapon
    } else {
        // bCanHaveMultipleCopies: stacks up to MaxCopies (0 = no limit); otherwise every one is its own item.
        ItemKind::Pickup {
            max_copies: if let Some(n) = find(p, "bCanHaveMultipleCopies").filter(|v| matches!(v, Value::Bool(true))).and_then(|_| crate::scripts::vitals::most_copies(class)) {
                n
            } else if matches!(find(p, "bCanHaveMultipleCopies"), Some(Value::Bool(true))) {
                match i(p, "maxCopies") {
                    // perk Combat Medic's Bag: PerkValue (5) more medkits and bio cells.
                    Some(n) if n > 0 && matches!(crate::tnmitems::canon(class), "MedKit" | "BioelectricCell") => {
                        n as u32 + crate::perks::value_if("PerkCombatMedicsBag").unwrap_or(0.0) as u32
                    }
                    Some(n) if n > 0 => n as u32,
                    _ => u32::MAX,
                }
            } else {
                1
            },
        }
    };
    let mut inv_size = (i(p, "invSlotsX").unwrap_or(1).max(1) as u32, i(p, "invSlotsY").unwrap_or(1).max(1) as u32);
    let mut large_icon = path(p, "largeIcon");
    let mut large_w = i(p, "largeIconWidth").unwrap_or(42).max(1) as u32;
    // The Nameless Mod's Legendary Shrunken: one column narrower.
    let default_w = inv_size.0;
    crate::legendary::shrink(class, &mut inv_size, &mut large_icon, &mut large_w, path(p, "Icon").as_deref(), default_w);
    inv_size = crate::perks::stripped(class, inv_size);
    ItemDef {
        class: class.to_string(),
        name: s(p, "ItemName"),
        article: {
            let a = s(p, "ItemArticle");
            if a.is_empty() {
                "a".into()
            } else {
                a
            }
        },
        pickup_message: s(p, "PickupMessage"),
        belt_name: s(p, "beltDescription"),
        icon: path(p, "Icon"),
        kind,
        inv_size,
        large_icon,
        large_size: (
            large_w,
            i(p, "largeIconHeight").unwrap_or(37).max(1) as u32,
        ),
        description: s(p, "Description"),
    }
}

/// New-game inventory (DeusExPlayer.ResetPlayer), described from the classes' own defaults.
pub fn starting_inventory(root: &std::path::Path) -> PlayerInventory {
    let mut db = unreal_pkg::classes::ClassDb::open(&root.join("System"));
    let mut inv = Inventory::default();
    // DXVIEW_GIVE="ClassA,ClassB" adds test items to the kit.
    let extra: Vec<String> = std::env::var("DXVIEW_GIVE")
        .map(|v| {
            v.split(',')
                .map(|x| x.trim().to_string())
                .filter(|x| !x.is_empty())
                .collect()
        })
        .unwrap_or_default();
    // The Nameless Mod's Trestkon.ResetPlayer gives none of JC's kit (his key ring and fists only).
    let base: &[&str] = if crate::tnmmode::active() { &[] } else { &["WeaponPistol", "WeaponProd", "MedKit"] };
    for class in base.iter().map(|s| s.to_string()).chain(extra) {
        let class = class.as_str();
        let d = db.defaults(class);
        if !d.is_empty() {
            let _ = inv.pick_up(&item_def(class, &d), 1);
            add_weapon_ammo(&mut inv, &d);
        }
    }
    // ResetPlayer: Credits = Default.Credits (JCDentonMale: 500).
    inv.credits = match unreal_pkg::props::find(&db.defaults(crate::tnmmode::player_class()), "Credits") {
        Some(Value::Int(n)) => (*n).max(0) as u32,
        _ => 500,
    };
    PlayerInventory(inv)
}

/// A picked-up weapon brings its PickupAmmoCount rounds of its ammo type.
pub fn add_weapon_ammo(inv: &mut Inventory, p: &[Property]) {
    if let (Some(Value::Path(a)), Some(n)) = (find(p, "AmmoName"), i(p, "PickupAmmoCount")) {
        if a.ends_with("AmmoNone") || n <= 0 {
            return;
        }
        let class = a.rsplit('.').next().unwrap_or("").to_string();
        match inv.ammo.iter_mut().find(|x| x.0 == class) {
            Some(x) => x.1 += n as u32,
            None => inv.ammo.push((class, n as u32)),
        }
    }
}

/// Distance along a ray to a vertical cylinder, as a fraction of the ray, if it hits.
pub fn ray_cylinder(start: DVec3, end: DVec3, c: DVec3, r: f64, h: f64) -> Option<f64> {
    let d = end - start;
    let s = start - c;
    let mut best: Option<f64> = None;
    let a = d.x * d.x + d.y * d.y;
    if a > 1e-12 {
        let b = 2.0 * (s.x * d.x + s.y * d.y);
        let cc = s.x * s.x + s.y * s.y - r * r;
        let disc = b * b - 4.0 * a * cc;
        if disc >= 0.0 {
            let t = (-b - disc.sqrt()) / (2.0 * a);
            if (0.0..=1.0).contains(&t) && (s.z + d.z * t).abs() <= h {
                best = Some(t);
            }
        }
    }
    if d.z.abs() > 1e-12 {
        for plane in [h, -h] {
            let t = (plane - s.z) / d.z;
            if (0.0..=1.0).contains(&t) {
                let p = s + d * t;
                if p.x * p.x + p.y * p.y <= r * r && best.is_none_or(|b| t < b) {
                    best = Some(t);
                }
            }
        }
    }
    best
}

/// What a frob can land on (frob_system): the nearest along the eye's ray.
enum Target {
    Mover(usize),
    Item(Entity),
    Body(Entity),
    Device(usize),
    Grenade(Entity),
    Bot(Entity),
    /// A pawn or decoration with conversations (Frob -> StartConversation(IM_Frob)).
    Talk(usize),
    /// Multiplayer: another player's body (Use heals him with one of our medkits).
    Mate(u8),
    /// Something of a mod's one walks through, by actor (scripts::Usable).
    Loose(usize),
}

/// The frob ray: from the eye along `dir`, MaxFrobDistance (112 units) to `end`; `wall` = the fraction where the
/// level stops it.
#[derive(Clone, Copy)]
struct FrobRay {
    eye: DVec3,
    dir: DVec3,
    end: DVec3,
    small: DVec3,
    wall: f64,
}

/// What frob_system's per-target steps read and write. Resources are reborrowed as `Mut`, so a step marks one
/// changed only where it writes it, as before (belt_ui watches the inventory).
struct FrobCx<'a> {
    level: &'a dx_level::Level,
    player: &'a Player,
    blockers: &'a crate::actors::Blockers,
    /// A left click with a lockpick, multitool or the key ring (ParseLeftClick: DoFrob(Self, inHand)).
    only_tool: bool,
    seed: &'a mut u64,
    hud: Mut<'a, HudMessage>,
    inv: Mut<'a, PlayerInventory>,
    mv: Mut<'a, Movers>,
    assets: Mut<'a, crate::weapons::RuntimeAssets>,
    weapons: Mut<'a, crate::weapons::Weapons>,
}

/// Use on another player: one medkit from the inventory heals him as it would heal us (MedKit.healAmount x the
/// Medicine skill), on his side of the game. Ours: the original has no way to treat another player.
fn frob_mate(cx: &mut FrobCx, id: u8) {
    let Some((name, health, dead)) = crate::netplay::mate(id) else { return };
    let has = cx.inv.0.items.iter().any(|i| i.def.class == "MedKit");
    // Modern (killphrase.rs): his whole phrase known, Use says it to his face.
    if crate::killphrase::can_speak(id) && crate::netplay::mate_down(id).is_none_or(|(_, ours)| !ours) {
        crate::killphrase::speak(id);
        return;
    }
    // Downed (downed.rs): a teammate's medkit revives; a rival's multitool interrogates.
    if let Some((true, ours)) = crate::netplay::mate_down(id) {
        let msg = if ours {
            if has {
                cx.inv.0.use_one("MedKit");
                crate::netplay::revive_player(id);
                crate::sound::play_player("DeusExSounds.Generic.MedicalHiss", 1.0, 256.0);
                format!("You got {name} back on his feet.")
            } else {
                format!("You need a medkit to revive {name}.")
            }
        } else if cx.inv.0.items.iter().any(|i| i.def.class == "Multitool") {
            crate::downed::begin_interrogation(id, cx.player.body.location);
            format!("Interrogating {name}...")
        } else {
            format!("{name} is down: finish him, or bring a multitool to make him talk.")
        };
        cx.hud.text = msg;
        cx.hud.time_left = 2.0;
        return;
    }
    let msg = if dead {
        format!("{name} is down.")
    } else if health >= 100 {
        format!("{name} doesn't need healing.")
    } else if !has {
        format!("You need a medkit to heal {name}.")
    } else {
        // Modern deathmatch: the Medic's Field Surgeon heals twice as much.
        let surgeon = if crate::dmchar::class_perk() == "medic" { 2.0 } else { 1.0 };
        let n = (30.0 * crate::abilities::skill("SkillMedicine") * surgeon).floor();
        cx.inv.0.use_one("MedKit");
        crate::netplay::heal_player(id, n);
        crate::sound::play_player("DeusExSounds.Generic.MedicalHiss", 1.0, 256.0);
        format!("Healed {name} ({} points)", n as i32)
    };
    cx.hud.text = msg;
    cx.hud.time_left = 2.0;
}

/// The queries frob_system's steps look through (pickups, pawns / bodies, grenades).
type FrobItems<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static PickupItem,
        Option<&'static Deco>,
        Option<&'static crate::destruct::Loose>,
    ),
>;
type FrobBodies<'w, 's> = Query<'w, 's, (Entity, &'static mut crate::ai::Npc, &'static Deco)>;
type FrobGrenades<'w, 's> = Query<'w, 's, (Entity, &'static mut crate::grenades::Grenade)>;

#[allow(clippy::too_many_arguments)]
pub fn frob_system(
    mut commands: Commands,
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    mut req: ResMut<FrobRequest>,
    cam: Single<&Transform, (With<FlyCam>, Without<SkyCam>)>,
    mut player: ResMut<Player>,
    level: Res<LevelRes>,
    mut mv: ResMut<Movers>,
    mut hud: ResMut<HudMessage>,
    mut inv: ResMut<PlayerInventory>,
    items: FrobItems,
    (mut bodies, mut assets, mut seed): (
        FrobBodies,
        ResMut<crate::weapons::RuntimeAssets>,
        Local<u64>,
    ),
    carrying: Res<crate::carry::Carrying>,
    (mut weapons, mut vis, mut picking): (
        ResMut<crate::weapons::Weapons>,
        Query<&mut Visibility, With<crate::ai::Npc>>,
        ResMut<movers::Picking>,
    ),
    (blockers, mut hacking, mut events, mut info, _root_dir, _ph): (
        Res<crate::actors::Blockers>,
        ResMut<crate::devices::Hacking>,
        ResMut<crate::devices::GameEvents>,
        ResMut<crate::info::InfoDisplay>,
        Res<GameRoot>,
        ResMut<crate::ai::PlayerHealth>,
    ),
    (mut grenades, net_items): (FrobGrenades, Query<&crate::netplay::NetItem>),
) {
    let _prof = crate::prof::scope("pickups::frob_system");
    debug_unlock(&keys, &mut player, &mut hud);
    // ParseLeftClick: with a lockpick or the key ring in hand a left click frobs the door it points at, with a
    // multitool a hackable device (DoFrob(Self, inHand)); right-click frobs anything.
    let tool = weapons
        .held
        .as_ref()
        .and_then(|h| ["lockpick", "multitool", "nanokeyring"].into_iter().find(|t| h.stats.class.eq_ignore_ascii_case(t)));
    let left_tool = tool.is_some() && mouse.just_pressed(MouseButton::Left);
    // The Nameless Mod: a punch presses the button or switch it lands on (WeaponFists.ProcessTraceHit).
    let fist_press = crate::trestkon::take_fist_press();
    let wants = mouse.just_pressed(MouseButton::Right) || req.0 || left_tool || fist_press;
    let punch_only = fist_press && !mouse.just_pressed(MouseButton::Right) && !req.0 && !left_tool;
    let only_tool = left_tool && !mouse.just_pressed(MouseButton::Right) && !req.0;
    req.0 = false;
    // Carrying a body (POVCorpse in hand), ParseRightClick still frobs a door or a device it points at; anything
    // else and the click throws the body (weapons.rs, which asks frobui::body_frob() first).
    let with_body = weapons.corpse.is_some();
    // A mod's script passing a use on to the original's rules (scripts.rs).
    let passed = crate::scripts::take_frob().and_then(|a| blockers.list.iter().position(|c| c.actor == a));
    let clicked = wants && !carrying.consumed && carrying.held.is_none() && (!with_body || crate::frobui::body_frob());
    if !clicked && passed.is_none() {
        return;
    }
    // Ray from the eye, MaxFrobDistance (112 units) long.
    let tf = *cam;
    let eye = bevy_to_ue(tf.translation.to_array());
    let eye = DVec3::new(eye[0] as f64, eye[1] as f64, eye[2] as f64);
    let f = tf.forward().as_vec3();
    let dir = DVec3::new(f.x as f64, f.z as f64, f.y as f64).normalize();
    let dir = crate::thirdperson::aim_dir(&level.0, eye, dir);
    let end = eye + dir * 112.0;
    let small = DVec3::splat(1.0);
    let level = &level.0;
    let wall = level.collision.trace(eye, end, small).fraction;
    let ray = FrobRay { eye, dir, end, small, wall };
    // A dart or throwing knife stuck in a wall, before anything else on the ray (DeusExProjectile.Frob).
    if !only_tool && !punch_only && passed.is_none() {
        if let Some((class, weapon)) = crate::projectiles::grab(eye, dir, 112.0 * wall, 12.0) {
            if weapon {
                let d = assets.classes.defaults(&class);
                let _ = give_weapon(&mut inv.0, &class, &d, 1, &mut assets);
            } else {
                match inv.0.ammo.iter_mut().find(|x| x.0 == class) {
                    Some(x) => x.1 += 1,
                    None => inv.0.ammo.push((class.clone(), 1)),
                }
            }
            let name = display_name(&mut assets.classes, &class);
            hud.text = format!("You picked up a {name}");
            hud.time_left = 3.0;
            return;
        }
    }

    let best = nearest_target(level, &blockers, &mv, ray, &items, &bodies, &grenades);
    let best = narrow_target(best, level, &blockers, &hacking, ray, tool, only_tool, with_body);
    // A test run's "frob this device" (loader GOTO "secs;<Actor>;frob"): as if the player looked at it.
    let best = FORCE_DEVICE.lock().ok().and_then(|mut f| f.take()).or(passed).map(|b| (Target::Device(b), 0.0)).or(best);
    if punch_only && passed.is_none() {
        let presses = matches!(best, Some((Target::Device(b), _))
            if blockers.list.get(b).and_then(|c| level.actors.get(c.actor)).is_some_and(|a| crate::trestkon::punch_presses(&a.class)));
        if !presses {
            return;
        }
    }
    let mut cx = FrobCx {
        level,
        player: &player,
        blockers: &blockers,
        only_tool,
        seed: &mut seed,
        hud: hud.reborrow(),
        inv: inv.reborrow(),
        mv: mv.reborrow(),
        assets: assets.reborrow(),
        weapons: weapons.reborrow(),
    };
    futz_owned(&cx, &best, &items);
    match best {
        Some((Target::Talk(b), _)) => {
            // Multiplayer: conversations are the host's.
            if crate::netplay::conversations_blocked() {
                cx.hud.text = "Only the host can talk to people.".into();
                cx.hud.time_left = 2.0;
            } else {
                crate::consys::request_frob(b);
            }
        }
        Some((Target::Mate(id), _)) => frob_mate(&mut cx, id),
        Some((Target::Loose(a), _)) => {
            crate::scripts::hand_over(a, crate::scripts::Ev::Frob, None);
        }
        Some((Target::Mover(idx), _)) => frob_mover(&mut cx, idx, &mut picking),
        Some((Target::Item(e), _)) => frob_item(&mut cx, e, &items, &net_items, &mut commands),
        Some((Target::Body(e), _)) => frob_body(&mut cx, e, &mut bodies, &mut vis),
        Some((Target::Bot(e), _)) => frob_bot(&mut cx, e, &mut bodies),
        Some((Target::Grenade(e), _)) => frob_grenade(&mut cx, e, &mut grenades, &mut commands),
        Some((Target::Device(b), _)) => frob_device(&mut cx, b, &mut hacking, &mut events, &mut info),
        None => crate::hands::right_click(&mut cx.weapons, &cx.inv),
    }
}

/// Debug Mode's PgUp: every locked door can be opened (off again outside Debug Mode).
fn debug_unlock(keys: &ButtonInput<KeyCode>, player: &mut ResMut<Player>, hud: &mut ResMut<HudMessage>) {
    if !crate::settings::debug_mode() && player.unlock_all {
        player.unlock_all = false;
    }
    if keys.just_pressed(KeyCode::PageUp) && crate::settings::debug_mode() {
        player.unlock_all = !player.unlock_all;
        hud.text = if player.unlock_all {
            "Debug: locked doors can be opened (PgUp to turn off)".into()
        } else {
            "Debug: door locks back on".into()
        };
        hud.time_left = 3.0;
    }
}

/// The nearest frobbable thing along the ray, short of the wall: grenades, usable decorations (talkers, devices),
/// movers, items, medical / repair bots, talking pawns, bodies.
fn nearest_target(
    level: &dx_level::Level,
    blockers: &crate::actors::Blockers,
    mv: &Movers,
    ray: FrobRay,
    items: &FrobItems,
    bodies: &FrobBodies,
    grenades: &FrobGrenades,
) -> Option<(Target, f64)> {
    let FrobRay { eye, end, small, wall, .. } = ray;
    let mut best: Option<(Target, f64)> = None;
    // Grenades (placed mines, thrown ones lying about).
    for (e, g) in grenades.iter() {
        if let Some(t) = ray_cylinder(eye, end, g.pos, 8.0, 6.0) {
            if t <= wall + 0.01 && best.as_ref().is_none_or(|(_, f)| t < *f) {
                best = Some((Target::Grenade(e), t));
            }
        }
    }
    // Usable decorations: buttons/switches with an Event, and hackable devices.
    for (&b, &de) in &blockers.deco {
        let c = blockers.list[b];
        if c.radius <= 0.0 || items.get(de).is_ok() {
            continue;
        }
        let p = &level.actors[c.actor].props;
        if find(p, "GroundSpeed").is_none() && crate::consys::has_conversations(b) {
            if let Some(t) = ray_cylinder(eye, end, c.center, c.radius + 2.0, c.height + 2.0) {
                if t <= wall + 0.01 && best.as_ref().is_none_or(|(_, f)| t < *f) {
                    best = Some((Target::Talk(b), t));
                }
            }
            continue;
        }
        if !device_like(&level.actors[c.actor]) && !crate::scripts::takes(c.actor, crate::scripts::Ev::Frob) {
            continue;
        }
        if let Some(t) = ray_cylinder(eye, end, c.center, c.radius + 2.0, c.height + 2.0) {
            if t <= wall + 0.01 && best.as_ref().is_none_or(|(_, f)| t < *f) {
                best = Some((Target::Device(b), t));
            }
        }
    }
    if let Some((u, t)) = crate::scripts::usable_on(eye, end) {
        if t <= wall + 0.01 && best.as_ref().is_none_or(|(_, f)| t < *f) {
            best = Some((Target::Loose(u.actor), t));
        }
    }
    for (idx, (info, rt)) in level.movers.iter().zip(&mv.rt).enumerate() {
        if let Some(h) = movers::trace_mover(info, rt, eye, end, small) {
            if h.fraction <= wall + 0.01 && best.as_ref().is_none_or(|(_, f)| h.fraction < *f) {
                best = Some((Target::Mover(idx), h.fraction));
            }
        }
    }
    for (e, it, deco, loose) in items {
        if it.actor.is_some_and(crate::scriptworld::is_hidden) {
            continue;
        }
        let center = match (deco, loose, it.actor) {
            (Some(d), _, _) => d.body.location,
            (_, Some(l), _) => l.pos,
            (_, _, Some(ai)) => {
                let l = level.actors[ai].location();
                DVec3::new(l[0] as f64, l[1] as f64, l[2] as f64)
            }
            _ => continue,
        };
        let g = |n: &str, d: f64| match find(&it.props, n) {
            Some(Value::Float(v)) => *v as f64,
            _ => d,
        };
        // A little generosity, as small items are hard to aim at.
        let (r, h) = (
            g("CollisionRadius", 8.0) + 4.0,
            g("CollisionHeight", 8.0) + 4.0,
        );
        if let Some(t) = ray_cylinder(eye, end, center, r, h) {
            if t <= wall + 0.01 && best.as_ref().is_none_or(|(_, f)| t < *f) {
                best = Some((Target::Item(e), t));
            }
        }
    }
    // Medical and repair bots (frobbable robots).
    for (e, npc, deco) in bodies {
        if npc.state == crate::ai::NpcState::Dead
            || !matches!(
                level.actors[npc.actor].class.as_str(),
                "MedicalBot" | "RepairBot"
            )
        {
            continue;
        }
        if let Some(t) = ray_cylinder(
            eye,
            end,
            deco.body.location,
            npc.params.radius,
            npc.params.height,
        ) {
            if t <= wall + 0.01 && best.as_ref().is_none_or(|(_, f)| t < *f) {
                best = Some((Target::Bot(e), t));
            }
        }
    }
    // Other players (multiplayer): Use heals them.
    for (_, npc, deco) in bodies {
        let Some(id) = npc.net_player else { continue };
        if npc.state == crate::ai::NpcState::Dead {
            continue;
        }
        if let Some(t) = ray_cylinder(eye, end, deco.body.location, npc.params.radius, npc.params.height) {
            if t <= wall + 0.01 && best.as_ref().is_none_or(|(_, f)| t < *f) {
                best = Some((Target::Mate(id), t));
            }
        }
    }
    // Live pawns with something to say.
    for (_, npc, deco) in bodies {
        if npc.state == crate::ai::NpcState::Dead || !crate::consys::has_conversations(npc.blocker)
        {
            continue;
        }
        if let Some(t) = ray_cylinder(
            eye,
            end,
            deco.body.location,
            npc.params.radius,
            npc.params.height,
        ) {
            if t <= wall + 0.01 && best.as_ref().is_none_or(|(_, f)| t < *f) {
                best = Some((Target::Talk(npc.blocker), t));
            }
        }
    }
    // Bodies (dead or unconscious pawns) lying on the floor: a low, wide cylinder around where they fell.
    for (e, npc, deco) in bodies {
        if npc.state != crate::ai::NpcState::Dead || npc.carried || crate::scriptworld::is_hidden(npc.actor) {
            continue;
        }
        let r = npc.params.radius * 2.0;
        // From the body's own collision: a dropped body flies and lands as a flat carcass (half height 7), so the
        // standing pawn's height put the frob cylinder under the floor and a body could only be picked up once (#72).
        let c = deco.body.location - DVec3::new(0.0, 0.0, deco.body.height - 10.0);
        // A ragdoll lies where it fell or was posed (Posable Bodies), not at its carcass: aim at it there (a body
        // posed away from where the pawn fell could not be used again).
        let c = crate::ragdoll::body_spot(npc.blocker, deco.body.location).map_or(c, |h| h - DVec3::new(0.0, 0.0, 4.0));
        if let Some(t) = ray_cylinder(eye, end, c, r, 14.0) {
            if t <= wall + 0.01 && best.as_ref().is_none_or(|(_, f)| t < *f) {
                best = Some((Target::Body(e), t));
            }
        }
    }
    best
}

/// What's in hand narrows the target: perk Long Reach reaches a device further off with the multitool; a
/// tool's left click only works doors (lockpick, key ring) or hackable devices (multitool); with a body in hand only
/// doors and devices are frobbed.
#[allow(clippy::too_many_arguments)]
fn narrow_target(
    mut best: Option<(Target, f64)>,
    level: &dx_level::Level,
    blockers: &crate::actors::Blockers,
    hacking: &crate::devices::Hacking,
    ray: FrobRay,
    tool: Option<&str>,
    only_tool: bool,
    with_body: bool,
) -> Option<(Target, f64)> {
    // perk Long Reach: a hackable device out of reach but in line, with the multitool.
    if best.is_none() && tool == Some("multitool") {
        if let Some((b, t)) = crate::devices::wireless_target(level, blockers, hacking, ray.eye, ray.dir) {
            best = Some((Target::Device(b), t));
        }
    }
    if only_tool {
        let multitool = tool == Some("multitool");
        best = match best {
            Some((Target::Mover(i), t)) if !multitool => Some((Target::Mover(i), t)),
            Some((Target::Device(b), t))
                if multitool && crate::devices::is_hackable(&level.actors[blockers.list[b].actor].props) =>
            {
                Some((Target::Device(b), t))
            }
            _ => None,
        };
    }
    if with_body {
        best = match best {
            Some((Target::Mover(i), t)) => Some((Target::Mover(i), t)),
            Some((Target::Device(b), t)) => Some((Target::Device(b), t)),
            _ => None,
        };
    }
    best
}

/// DeusExPlayer.DoFrob: messing with something bOwned is a Futz for pawns who see it (reactions.rs).
fn futz_owned(cx: &FrobCx, best: &Option<(Target, f64)>, items: &FrobItems) {
    // DeusExPlayer.DoFrob: messing with something bOwned is a Futz for pawns who see it (reactions.rs).
    let (level, blockers, mv, player) = (cx.level, cx.blockers, &cx.mv, cx.player);
    let owned = |p: &[unreal_pkg::props::Property]| matches!(find(p, "bOwned"), Some(Value::Bool(true)));
    let at = match best {
        Some((Target::Mover(i), _)) => owned(&level.actors[level.movers[*i].actor].props).then(|| mv.rt[*i].location),
        Some((Target::Device(b), _)) => {
            let c = blockers.list[*b];
            owned(&level.actors[c.actor].props).then_some(c.center)
        }
        // perk Sleight of Hand: taking someone's things goes unnoticed.
        Some((Target::Item(_), _)) if crate::perks::has("PerkSleightOfHand") => None,
        Some((Target::Item(e), _)) => items.get(*e).ok().and_then(|(_, it, _, _)| {
            owned(&it.props).then(|| it.actor.map_or(player.body.location, |a| {
                let l = level.actors[a].location();
                glam::DVec3::new(l[0] as f64, l[1] as f64, l[2] as f64)
            }))
        }),
        _ => None,
    };
    if let Some(at) = at {
        crate::reactions::futz(at);
    }
}

/// DeusExMover.Frob: the key ring toggles a lock it has the key for, a lockpick starts picking, else the door is
/// worked (movers::frob).
fn frob_mover(cx: &mut FrobCx, idx: usize, picking: &mut ResMut<movers::Picking>) {
    let (level, only_tool) = (cx.level, cx.only_tool);
    let (mv, hud, weapons) = (&mut cx.mv, &mut cx.hud, &cx.weapons);
    println!(
        "FROB mover {} ({})",
        level.movers[idx].name, level.movers[idx].tag
    );
    // Modern (lockdown.rs): a multitool forces a door a lockdown sealed.
    if crate::lockdown::try_override(idx, weapons.held.as_ref().is_some_and(|h| h.stats.class == "Multitool"), hud) {
        return;
    }
    // DeusExMover.Frob with the NanoKey ring in hand: a door that takes a key it has toggles its lock (and
    // every mover with the same Tag).
    // ParseRightClick is DoFrob(Self, None): only a left click works the door with what's in hand.
    let with_ring = only_tool
        && weapons
            .held
            .as_ref()
            .is_some_and(|h| h.stats.class == "NanoKeyRing");
    let key_needed = match find(&level.actors[level.movers[idx].actor].props, "KeyIDNeeded") {
        Some(Value::Name(k)) if k != "None" => k.clone(),
        _ => String::new(),
    };
    if with_ring && !key_needed.is_empty() && mv.rt[idx].lock_strength > 0.0 {
        crate::sound::play_player("DeusExSounds.Generic.KeysRattling", 1.0, 0.0);
        crate::weapons::play_keyring_use();
        hud.text = if crate::keys::has(&key_needed) {
            let lock = !mv.rt[idx].locked;
            let tag = level.movers[idx].tag.clone();
            for (j, info) in level.movers.iter().enumerate() {
                if j == idx
                    || (!tag.is_empty()
                        && !tag.eq_ignore_ascii_case("DeusExMover")
                        && info.tag.eq_ignore_ascii_case(&tag))
                {
                    mv.rt[j].locked = lock;
                }
            }
            crate::netplay::set_lock(idx, lock);
            if lock {
                "Your NanoKey Ring locked it".into()
            } else {
                "Your NanoKey Ring unlocked it".into()
            }
        } else if mv.rt[idx].locked {
            "Your NanoKey Ring doesn't have the right code".into()
        } else {
            "It's already unlocked".into()
        };
        hud.time_left = 3.0;
        return;
    }
    // A lockpick in hand on a locked, pickable door starts picking it.
    let with_pick = only_tool
        && weapons
            .held
            .as_ref()
            .map(|h| h.stats.class == "Lockpick")
            .unwrap_or(false);
    if with_pick && mv.rt[idx].locked && mv.rt[idx].key_num == 0 {
        if picking.0.is_some() {
            hud.text = "Picking the lock...".into();
        } else if let Some(job) = movers::start_picking(level, mv, idx) {
            picking.0 = Some(job);
            hud.text = "Picking the lock...".into();
        } else {
            hud.text = "It's locked".into();
        }
        hud.time_left = 2.0;
        return;
    }
    if with_pick
        && !mv.rt[idx].locked
        && mv.rt[idx].key_num == 0
        && mv.rt[idx].pickable
        && mv.rt[idx].lock_strength <= 0.0
    {
        hud.text = "It's already unlocked".into();
        hud.time_left = 2.0;
        return;
    }
    // Optional (setting NoisyObjects): a door with sounds makes a noise when used.
    if unreal_pkg::props::find(&level.actors[level.movers[idx].actor].props, "OpeningSound").is_some() {
        crate::optfixes::object_noise(mv.rt[idx].location, 128.0);
    }
    // Multiplayer: the host's door is the one that counts (a joiner's opens here at once and his follows).
    crate::netplay::frob_mover(idx);
    if let Some(msg) =
        movers::frob(level, mv, idx, cx.player.body.location, cx.player.unlock_all)
    {
        println!("FROB message: {msg}");
        hud.text = msg;
        hud.time_left = 3.0;
    }
}

/// Picking an item up: augmentation canisters keep what they hold, NanoKeys go onto the ring, weapons bring their
/// ammo (give_weapon), anything else into the inventory (or, with no room, used on the spot: FloorConsumables).
fn frob_item(cx: &mut FrobCx, e: Entity, items: &FrobItems, net_items: &Query<&crate::netplay::NetItem>, commands: &mut Commands) {
    let Ok((_, it, _, _)) = items.get(e) else {
        return;
    };
    let net = net_items.get(e).ok().map(|n| n.0);
    // Multiplayer: an item dropped in the world is everyone's - a joiner asks the host for it (first come, first
    // served) and gets it when the host says so (net_give_system).
    if let Some(id) = net {
        if crate::netplay::is_client() {
            crate::netplay::ask_item(id);
            commands.entity(e).remove::<PickupItem>().insert((crate::netplay::NetItemAsked, Visibility::Hidden));
            return;
        }
    }
    // Deathmatch: placed pickups are everyone's and come back after their respawn time (deathmatch.rs); a joiner
    // asks the host for one and gets it when the host says (net_give_system).
    if let Some(a) = it.actor.filter(|_| net.is_none()) {
        match crate::deathmatch::frob_placed(a) {
            crate::deathmatch::Frob::Normal => {}
            crate::deathmatch::Frob::Asked => {
                crate::deathmatch::hide(commands, e, it);
                return;
            }
            crate::deathmatch::Frob::Stay => {
                // DeusExWeapon in a net game (bWeaponStay): a copy (or its rounds) for whoever touches it.
                let props = crate::deathmatch::pickup_props(&it.class, &it.props);
                take_pickup(&mut cx.inv, &mut cx.hud, &mut cx.assets, &mut cx.weapons.floor_use, &it.class, &props);
                return;
            }
            crate::deathmatch::Frob::Take => {
                let (class, props) = (it.class.clone(), crate::deathmatch::pickup_props(&it.class, &it.props));
                if take_pickup(&mut cx.inv, &mut cx.hud, &mut cx.assets, &mut cx.weapons.floor_use, &class, &props) {
                    crate::deathmatch::taken(a);
                    crate::deathmatch::hide(commands, e, it);
                }
                return;
            }
        }
    }
    let (class, props) = (it.class.clone(), it.props.clone());
    // The Nameless Mod's item refusal (Trestkon.HandleItemPickup).
    if crate::tnmmode::active() {
        let name = match find(&cx.assets.classes.defaults(&class), "ItemName") {
            Some(Value::Str(n)) => n.clone(),
            _ => class.clone(),
        };
        if let Some(msg) = crate::tnmmode::refuse_pickup(e, &class, &name) {
            crate::classic_hud::client_message(&msg);
            return;
        }
    }
    if take_pickup(&mut cx.inv, &mut cx.hud, &mut cx.assets, &mut cx.weapons.floor_use, &class, &props) {
        commands.entity(e).try_despawn();
        if let Some(id) = net {
            crate::netplay::item_taken(id);
        }
    }
}

/// Pick up an item (class with its properties): into the inventory, onto the key ring, or used where it lies.
fn hud_no_room(msg: &str, def: &imsim_core::inventory::ItemDef) -> bool {
    msg.starts_with(&imsim_core::inventory::no_room(def))
}

/// uc: DeusExPickup.HandlePickupQuery
/// uc: AugmentationCannister.Pickup.Frob
/// uc: AugmentationCannister.SpawnCopy
/// uc: SkilledTool.PickupFunction
/// False when it stays where it is (no room).
fn take_pickup(
    inv: &mut PlayerInventory,
    hud: &mut HudMessage,
    assets: &mut crate::weapons::RuntimeAssets,
    floor_use: &mut Option<String>,
    class: &str,
    props: &[Property],
) -> bool {
    // Full of that kind of ammo: it stays where it is.
    if let Some(m) = crate::ammo::refused(&inv.0, assets, class) {
        hud.text = m;
        hud.time_left = 3.0;
        return false;
    }
    // Framing (framing.rs): a weapon stays registered to its owner.
    crate::framing::picked_up(class, props);
    // AugmentationCannister: what it holds (AddAugs) is kept with it for the medical bot.
    if class == "AugmentationCannister" {
        let aug = |k: u32| {
            props
                .iter()
                .find(|p| p.name == "AddAugs" && p.index == k)
                .and_then(|p| match &p.value {
                    Value::Name(n) if n != "None" => Some(n.clone()),
                    _ => None,
                })
                .unwrap_or_default()
        };
        let def = item_def(class, props);
        return match crate::augcan::add(inv, &def, [aug(0), aug(1)]) {
            Ok(m) => {
                hud.text = m;
                hud.time_left = 3.0;
                crate::classic_hud::received(class);
                true
            }
            Err(m) => {
                // No room: it stays where it is.
                hud.text = m;
                hud.time_left = 3.0;
                false
            }
        };
    }
    // NanoKey.GiveTo: straight onto the ring.
    if class == "NanoKey" {
        let id = match find(props, "KeyID") {
            Some(Value::Name(k)) => k.clone(),
            _ => String::new(),
        };
        let desc = match find(props, "Description") {
            Some(Value::Str(d)) => d.clone(),
            _ => "NanoKey".into(),
        };
        hud.text = crate::keys::give(&id, &desc);
        hud.time_left = 3.0;
        return true;
    }
    let def = item_def(class, props);
    let copies = i(props, "NumCopies").unwrap_or(1).max(1) as u32;
    let before = inv.0.items.len()
        + inv.0.credits as usize
        + inv.0.ammo.iter().map(|x| x.1 as usize).sum::<usize>()
        + inv.0.items.iter().map(|x| x.count as usize).sum::<usize>();
    let rounds = i(props, "PickupAmmoCount").unwrap_or(0).max(0) as u32;
    let got = if def.kind == ItemKind::Weapon {
        give_weapon(&mut inv.0, class, props, rounds, assets)
    } else {
        inv.0.pick_up(&def, copies)
    };
    let Some(msg) = got else { return false };
    // The Nameless Mod: a weapon a script took off the player goes back in its old belt slot
    // (tnmHUDObjectBelt.AddObjectToBelt with TNMWeapon.lastBeltPos).
    // uc: tnmHUDObjectBelt.AddObjectToBelt
    if let Some(slot) = i(props, "lastBeltPos").filter(|&n| n > 0).map(|n| n as usize) {
        if slot < inv.0.belt_slots() {
            if let Some(idx) = inv.0.items.iter().rposition(|x| x.def.class == class) {
                inv.0.belt_assign(idx, slot);
            }
        }
    }
    let after = inv.0.items.len()
        + inv.0.credits as usize
        + inv.0.ammo.iter().map(|x| x.1 as usize).sum::<usize>()
        + inv.0.items.iter().map(|x| x.count as usize).sum::<usize>();
    if after != before {
        crate::gear::picked_up(&mut inv.0, class, props);
    }
    println!("PICKUP {} -> {msg}", class);
    // Setting PickupSize: "... [2x3]" when it didn't fit.
    let msg = if setting!("PickupSize") > 0.5 && msg == imsim_core::inventory::no_room(&def) {
        format!("{msg} [{}x{}]", def.inv_size.0, def.inv_size.1)
    } else {
        msg
    };
    if hud_no_room(&msg, &def) && crate::classtree::is_a(class, "WeaponFireStaff") {
        crate::tnmach::firestaff_no_room();
    }
    hud.text = msg;
    hud.time_left = 3.0;
    let shown = match def.kind {
        ItemKind::Credits { .. } => their!("bCreditsShowReceivedItemsWindow"),
        ItemKind::Ammo { .. } => their!("bAlwaysShowReceivedItemsWindow"),
        _ => false,
    };
    if shown && after != before {
        crate::classic_hud::received(class);
    }
    if after != before {
        true
    } else if copies == 1
        && setting!("FloorConsumables") > 0.5
        && (matches!(crate::tnmitems::canon(class), "MedKit" | "BioelectricCell" | "Candybar" | "Sodacan" | "SoyFood" | "Liquor40oz" | "WineBottle" | "Cigarettes")
            || (crate::tnmmode::active() && matches!(class, "Beans" | "KetchupBar" | "PlasticCoffee" | "PlasticCoffeeDecaf")))
    {
        // Ours: no room for it, so use it where it lies.
        *floor_use = Some(class.to_string());
        true
    } else {
        false
    }
}

/// DeusExCarcass.Frob: a nanokey the pawn carried goes onto the ring; a body with nothing left on it is picked up
/// (POVCorpse) if our hands are empty; else it is searched (InitialInventory) once.
fn frob_body(
    cx: &mut FrobCx,
    e: Entity,
    bodies: &mut FrobBodies,
    vis: &mut Query<&mut Visibility, With<crate::ai::Npc>>,
) {
    let Ok((_, mut npc, _)) = bodies.get_mut(e) else {
        return;
    };
    let level = cx.level;
    let (inv, hud, assets, seed) = (&mut cx.inv, &mut cx.hud, &mut cx.assets, &mut *cx.seed);
    if *seed == 0 {
        *seed = 0x1234_5678_9ABC_DEF1;
    }
    let mut rnd = || {
        *seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((*seed >> 33) as u32) % 4
    };
    let mut msgs: Vec<String> = Vec::new();
    // Modern (uniforms.rs): Use on a knocked-out guard takes his uniform first.
    if crate::uniforms::try_take(npc.actor, &level.actors[npc.actor].class, npc.knocked_out, hud) {
        return;
    }
    // Multiplayer: bodies are everyone's - a joiner's search is the host's to resolve (net_give_system shows what
    // he found); nobody else finds it again.
    if npc.net.is_some() && crate::netplay::is_client() {
        crate::netplay::search(npc.actor);
        return;
    }
    // A nanokey the pawn carried (PickupDistributor) goes onto the ring.
    let a = &level.actors[npc.actor];
    let key_msg = crate::keys::take_from(crate::ai::actor_tag(a)).or_else(|| {
        match find(&a.props, "BindName") {
            Some(Value::Str(b)) => crate::keys::take_from(b),
            _ => None,
        }
    });
    let got_key = key_msg.is_some();
    if got_key {
        // DeusExCarcass.Frob: PickupNanoKey + AddReceivedItem.
        crate::classic_hud::received("NanoKey");
    }
    msgs.extend(key_msg);
    // DeusExCarcass.Frob: a body with nothing left on it is picked up (POVCorpse) if our hands are empty.
    let has_loot = !npc.searched
        && (npc.given.iter().any(|g| !g.0.starts_with("Ammo") && !npc.dropped.contains(&g.0)) || level.actors[npc.actor].props.iter().any(|x| {
            x.name == "InitialInventory"
                && matches!(&x.value, Value::Item(p, _) if { let c = p.rsplit('.').next().unwrap_or(""); !c.is_empty() && c != "None" && !c.starts_with("Ammo") && !npc.dropped.iter().any(|d| d == c) })
        }));
    let robot = npc.hp_body.robot;
    // Posable Bodies: a ragdolled body with nothing (left) on it is taken hold of and dragged (ragdoll.rs) instead of
    // picked up whole - whatever is in hand.
    if !has_loot && !got_key && !robot && crate::ragdoll::is_ragdolled(npc.blocker) {
        npc.searched = true;
        crate::ragdoll::request_grab(npc.blocker);
        return;
    }
    // (An overhaul may search first and only then lift, and may have the weapon put away for it.)
    let first = !npc.searched && their!("bEnhancedCorpseInteractions");
    let free = cx.weapons.held.is_none() || setting!("their:iAutoHolster") > 0.5;
    if !has_loot && !got_key && free && !robot && !first {
        npc.searched = true;
        npc.carried = true;
        if let Ok(mut v) = vis.get_mut(e) {
            v.set_if_neq(Visibility::Hidden);
        }
        cx.weapons.want_corpse = Some(e);
        let bind = match find(&level.actors[npc.actor].props, "BindName") {
            Some(Value::Str(b)) if !b.is_empty() => b.clone(),
            _ => crate::ai::actor_tag(&level.actors[npc.actor]).to_string(),
        };
        crate::carry::set_carried_bind(&bind);
        println!("CARRY body {}", level.actors[npc.actor].name);
        return;
    }
    if !npc.searched {
        npc.searched = true;
        if their!("bClearReceivedDisplay") {
            crate::classic_hud::clear_received();
        }
        let loot = body_loot(level, &npc);
        let owner = level.actors[npc.actor].class.clone();
        msgs.extend(give_loot(inv, assets, &mut rnd, &owner, &loot));
    }
    // DeusExCarcass.AddReceivedItem prints "You found:" once, then each item's pickup message follows.
    hud.text = if msgs.is_empty() {
        "You don't find anything".into()
    } else {
        format!("You found:\n{}", msgs.join("\n"))
    };
    hud.time_left = 3.0;
    println!(
        "SEARCH {} -> {}",
        level.actors[npc.actor].name,
        hud.text.replace('\n', " | ")
    );
}

/// What a body has on it to find: InitialInventory (class, count), less loose ammo and what it already dropped.
fn body_loot(level: &dx_level::Level, npc: &crate::ai::Npc) -> Vec<(String, i32)> {
    let a = &level.actors[npc.actor];
    let mut out = Vec::new();
    for x in a.props.iter().filter(|x| x.name == "InitialInventory") {
        let Value::Item(path, count) = &x.value else {
            continue;
        };
        let class = path.rsplit('.').next().unwrap_or("").to_string();
        if class.is_empty() || class == "None" || class.starts_with("Ammo") {
            continue; // DeusExCarcass.Frob destroys loose ammo
        }
        if npc.dropped.contains(&class) {
            continue; // dropped when an arm was shot off
        }
        out.push((class, *count));
    }
    out.extend(npc.given.iter().filter(|g| !g.0.starts_with("Ammo") && !npc.dropped.contains(&g.0)).cloned());
    out
}

/// DeusExCarcass.Frob's search: each item found goes into the inventory; the pickup messages.
fn give_loot(
    inv: &mut PlayerInventory,
    assets: &mut crate::weapons::RuntimeAssets,
    rnd: &mut dyn FnMut() -> u32,
    owner_class: &str,
    loot: &[(String, i32)],
) -> Vec<String> {
    let mut msgs = Vec::new();
    for (class, count) in loot {
        let class = class.clone();
        let count = *count;
        let d = assets.classes.defaults(&class);
        if d.is_empty() {
            continue;
        }
        let def = item_def(&class, &d);
        let before = inv.0.items.iter().map(|x| x.count).sum::<u32>() + inv.0.items.len() as u32;
        let ammo_before: u32 = inv.0.ammo.iter().map(|x| x.1).sum();
        if def.kind == ItemKind::Weapon {
            // Weapons carry 1-4 random rounds (grenades 1); if we own the gun already we only take the ammo.
            let grenade = matches!(class.as_str(), "WeaponLAM" | "WeaponGasGrenade" | "WeaponEMPGrenade" | "WeaponNanoVirusGrenade");
            let rounds = if grenade { 1 } else { rnd() + 1 };
            // Augmentique: the owner's weapon skin is found (GetSkinFromCarcass / UnlockSkin).
            let item_name = match find(&d, "ItemName") {
                Some(Value::Str(n)) => n.clone(),
                _ => String::new(),
            };
            if let Some(m) = crate::augmentique::take_weapon_from(owner_class, &class, &item_name) {
                crate::classic_hud::client_message(&m);
            }
            let owned = inv.0.items.iter().any(|x| x.def.class == class);
            if crate::legendary::on() {
                let from = crate::legendary::pawn_weapon(owner_class, &class);
                crate::legendary::acquire(&mut assets.classes, &class, crate::legendary::mission(), from);
            }
            if let Some(m) = give_weapon(&mut inv.0, &class, &d, rounds, assets) {
                msgs.push(m);
            }
            // AddReceivedItem: the weapon, or its ammo if we had the weapon already.
            let got_weapon = !owned && inv.0.items.iter().any(|x| x.def.class == class);
            if got_weapon {
                crate::classic_hud::received(&class);
            } else if inv.0.ammo.iter().map(|x| x.1).sum::<u32>() > ammo_before {
                if let Some(Value::Path(a)) = find(&d, "AmmoName") {
                    crate::classic_hud::received(a.rsplit('.').next().unwrap_or(""));
                }
            }
        } else if let Some(m) = inv.0.pick_up(&def, count.max(1) as u32) {
            msgs.push(m);
            if inv.0.items.iter().map(|x| x.count).sum::<u32>() + inv.0.items.len() as u32 > before
                || def.kind != ItemKind::Weapon && matches!(def.kind, ItemKind::Credits { .. })
            {
                crate::classic_hud::received(&class);
            }
        }
    }
    msgs
}

/// Multiplayer: items the host handed us, what we found on bodies there; the host answers joiners' searches.
#[allow(clippy::too_many_arguments)]
pub fn net_give_system(
    mut inv: ResMut<PlayerInventory>,
    mut hud: ResMut<HudMessage>,
    mut assets: ResMut<crate::weapons::RuntimeAssets>,
    mut weapons: ResMut<crate::weapons::Weapons>,
    mut npcs: Query<&mut crate::ai::Npc>,
    level: Res<LevelRes>,
    player: Res<Player>,
    mut seed: Local<u64>,
) {
    if crate::netplay::role() == crate::netplay::Role::Off {
        return;
    }
    let level = &level.0;
    if *seed == 0 {
        *seed = 0x2468_ACE0_1357_9BDF;
    }
    let mut rnd = || {
        *seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((*seed >> 33) as u32) % 4
    };
    if crate::netplay::is_host() {
        for (peer, actor) in crate::netplay::take_searches() {
            let mut items = Vec::new();
            let mut key = None;
            if let Some(mut npc) = npcs.iter_mut().find(|n| n.actor == actor && n.net.is_none()) {
                if !npc.searched {
                    npc.searched = true;
                    items = body_loot(level, &npc);
                    let a = &level.actors[npc.actor];
                    key = crate::keys::take_carried(crate::ai::actor_tag(a)).or_else(|| match find(&a.props, "BindName") {
                        Some(Value::Str(b)) => crate::keys::take_carried(b),
                        _ => None,
                    });
                }
            }
            crate::netplay::send_loot(peer, actor, items, key);
        }
        return;
    }
    // Deathmatch: placed pickups the host gave us.
    for actor in crate::deathmatch::take_granted_placed() {
        if let Some((class, props)) = crate::deathmatch::placed_item(level, actor as usize) {
            let props = crate::deathmatch::pickup_props(&class, &props);
            let _ = take_pickup(&mut inv, &mut hud, &mut assets, &mut weapons.floor_use, &class, &props);
        }
    }
    for it in crate::netplay::take_granted() {
        if env_on!("DXVIEW_NETLOG") {
            println!("NETITEM granted {}", it.class);
        }
        let mut props = assets.classes.defaults(&it.class).to_vec();
        for x in crate::netplay::game_props(&it.extra) {
            props.retain(|p| !(p.name.eq_ignore_ascii_case(&x.name) && p.index == x.index));
            props.push(x);
        }
        if let Some(n) = it.ammo {
            props.retain(|p| !(p.name.eq_ignore_ascii_case("PickupAmmoCount") && p.index == 0));
            props.push(Property { name: "PickupAmmoCount".into(), index: 0, value: Value::Int(n) });
        }
        if !take_pickup(&mut inv, &mut hud, &mut assets, &mut weapons.floor_use, &it.class, &props) {
            // No room: it goes back down at our feet, for anyone.
            let extra = crate::netplay::game_props(&it.extra);
            crate::netplay::throw_item(&it.class, player.body.location, DVec3::new(0.0, 0.0, 50.0), it.ammo, &extra);
        }
    }
    for (actor, loot, key) in crate::netplay::take_loot() {
        let mut msgs = Vec::new();
        if let Some((id, desc)) = key {
            crate::classic_hud::received("NanoKey");
            msgs.push(crate::keys::give(&id, &desc));
        }
        let owner = level.actors.get(actor).map(|a| a.class.clone()).unwrap_or_default();
        msgs.extend(give_loot(&mut inv, &mut assets, &mut rnd, &owner, &loot));
        if let Some(mut npc) = npcs.iter_mut().find(|n| n.actor == actor) {
            npc.searched = true;
        }
        hud.text = if msgs.is_empty() { "You don't find anything".into() } else { format!("You found:\n{}", msgs.join("\n")) };
        hud.time_left = 3.0;
    }
}

/// MedicalBot / RepairBot.Frob: the bot stops and raises its arm, and its screen opens.
fn frob_bot(cx: &mut FrobCx, e: Entity, bodies: &mut FrobBodies) {
    // MedicalBot / RepairBot.Frob: the bot stops and raises its arm, and its screen opens
    // (HUDMedBotAddAugsScreen when an augmentation canister is carried, else HUDMedBotHealthScreen;
    // HUDRechargeWindow for a repair bot).
    let Ok((_, mut npc, _)) = bodies.get_mut(e) else {
        return;
    };
    let medic = cx.level.actors[npc.actor].class == "MedicalBot";
    // Setting StreamlinedRepairBot: a bot that is still
    // recharging just says so instead of opening its screen.
    if !medic && npc.service_cooldown > 0.0 && setting!("StreamlinedRepairBot") > 0.5 {
        cx.hud.text = format!("Recharging... {} seconds remaining", npc.service_cooldown.ceil() as i32);
        cx.hud.time_left = 2.0;
        return;
    }
    npc.service_pause = 1.0e9;
    npc.service_shown = false;
    crate::inventory_screen::open_bot(e, medic);
}

/// DeusExProjectile.Frob: disarming a mine (grenades::frob_grenade); one that's taken becomes its weapon.
fn frob_grenade(cx: &mut FrobCx, e: Entity, grenades: &mut FrobGrenades, commands: &mut Commands) {
    let Ok((_, mut g)) = grenades.get_mut(e) else {
        return;
    };
    // An overhaul asks for some skill before another's mine can be taken and used again.
    if g.disabled && (g.from.is_some() || g.placed) && rule!("bRearmSkillRequired") && !g.weapon.is_empty() {
        let d = cx.assets.classes.defaults(&g.class);
        let need = i(&d, "rearmSkillRequired").unwrap_or(0);
        if (crate::abilities::skill_level("SkillDemolition") as i32) < need {
            cx.hud.text = "You lack the demolition skill to rearm this".into();
            cx.hud.time_left = 2.0;
            return;
        }
    }
    let (msg, take) = crate::grenades::frob_grenade(&mut g);
    if let Some(m) = msg {
        cx.hud.text = m;
        cx.hud.time_left = 2.0;
    }
    // Multiplayer: a joiner's copy of the host's grenade - the host disarms it / hands it over for everyone.
    if g.remote {
        crate::netplay::grenade_frob_out(g.net);
    }
    if take && !g.weapon.is_empty() {
        crate::netplay::grenade_gone(g.net, false);
        // DeusExProjectile.Frob: becomes its weapon (one grenade).
        let class = g.weapon.clone();
        let d = cx.assets.classes.defaults(&class);
        if let Some(m) = give_weapon(&mut cx.inv.0, &class, &d, 1, &mut cx.assets) {
            cx.hud.text = m;
            cx.hud.time_left = 2.0;
        }
        commands.entity(e).try_despawn();
    }
}

/// TNMInformationDevices.Frob and its subclasses' additions: the page turns, the notetag note, the image; papers
/// that clear themselves away afterwards (POPaper, NWPaper, tnmDataCubeDisposable: destroyed, so their window goes
/// at once); the source-code cube's flag and infolink (SourceCodeCube.Frob).
fn frob_tnm_readable(cx: &mut FrobCx, b: usize, info: &mut ResMut<crate::info::InfoDisplay>) {
    use unreal_pkg::props::Value;
    let blockers = cx.blockers;
    let actor = blockers.list[b].actor;
    let a = &cx.level.actors[actor];
    let assets = &mut cx.assets;
    let defaults = assets.classes.defaults(&a.class);
    // Placed values first, then the class's.
    let get = |k: &str| find(&a.props, k).or_else(|| find(&defaults, k)).cloned();
    let str_p = |k: &str, d: &str| match get(k) {
        Some(Value::Str(v)) => v,
        _ => d.to_string(),
    };
    let mut tags: Vec<String> = Vec::new();
    for p in a.props.iter().filter(|p| p.name.eq_ignore_ascii_case("textTag")) {
        if let Value::Name(n) = &p.value {
            let i = p.index as usize;
            if tags.len() <= i {
                tags.resize(i + 1, String::new());
            }
            if n != "None" {
                tags[i] = n.clone();
            }
        }
    }
    let pages = match get("numberofpages") {
        Some(Value::Int(n)) => n,
        _ => 1,
    };
    let note_tag = match get("notetag") {
        Some(Value::Name(n)) if n != "None" => n,
        _ => String::new(),
    };
    let is = |c: &str| crate::classtree::is_a(&a.class, c);
    let source_cube = is("SourceCodeCube");
    let alt = matches!(get("bAltTags"), Some(Value::Bool(true))) || source_cube;
    let package = str_p("TextPackage", "tnmText");
    let no_text = str_p("msgNoText", "There's nothing interesting to read");
    let image_label = str_p("ImageLabel", "[Image: %s]");
    let added = str_p("AddedToDatavaultLabel", "Image %s added to DataVault");
    let next = str_p("nextpagetext", "next >");
    let prev = str_p("prevpagetext", "< back");
    let total = str_p("totalpagetext", "%d / %d");
    let image = match get("imageClass") {
        Some(Value::Path(p)) => p.rsplit('.').next().map(|c| {
            let d = assets.classes.defaults(c);
            let desc = match find(&d, "imageDescription") {
                Some(Value::Str(v)) => v.clone(),
                _ => c.to_string(),
            };
            (c.to_string(), desc)
        }),
        _ => None,
    };
    let system = assets.lib.system_dir().to_path_buf();
    let r = crate::info::TnmReadable {
        package: &package,
        tags: &tags,
        pages,
        alt_prefix: alt.then_some("SourceCube_"),
        note_tag: &note_tag,
        page_texts: (&next, &prev, &total),
    };
    match info.frob_tnm(&system, &r, b, image.as_ref().map(|(c, d)| (c.as_str(), d.as_str())), (&image_label, &added)) {
        crate::info::Frobbed::Opened(Some(v)) => crate::consys::add_vault_note(&v),
        crate::info::Frobbed::NoText => crate::classic_hud::client_message(&no_text),
        _ => {}
    }
    if source_cube {
        // SourceCodeCube.Frob: a flag and an infolink, done by the mission script side.
        crate::missions::game_event("#SourceCodeCubeFrob");
    }
    if is("POPaper") || is("NWPaper") || is("tnmDataCubeDisposable") {
        // Destroyed() takes the window down with it.
        info.open = None;
        crate::scriptworld::mark_hidden(actor, true);
        crate::scriptworld::push(crate::scriptworld::ActorReq::Destroy(crate::scriptworld::ActorSel::tag(&format!(
            "#actor{actor}"
        ))));
    }
}

/// A device to frob on the next use request whatever the player looks at (test runs).
pub static FORCE_DEVICE: std::sync::Mutex<Option<usize>> = std::sync::Mutex::new(None);

/// Frobbing a device: Augmentique outfit boxes, computers and ATMs (log in), readables (InformationDevices.Frob),
/// fixtures, then buttons / keypads / hackables (devices::frob_device).
fn frob_device(
    cx: &mut FrobCx,
    b: usize,
    hacking: &mut ResMut<crate::devices::Hacking>,
    events: &mut ResMut<crate::devices::GameEvents>,
    info: &mut ResMut<crate::info::InfoDisplay>,
) {
    let blockers = cx.blockers;
    let a = &cx.level.actors[blockers.list[b].actor];
    let tool = cx.weapons.held.as_ref().map(|h| h.stats.class.clone());
    let tool = tool
        .as_deref()
        .filter(|t| cx.only_tool && (*t == "Multitool" || *t == "Lockpick"));
    println!("FROB device {} ({})", a.name, a.class);
    // A mod's own script for it.
    if !crate::scripts::passed(blockers.list[b].actor) && crate::scripts::hand_over(blockers.list[b].actor, crate::scripts::Ev::Frob, None) {
        return;
    }
    // The Nameless Mod's easter eggs (EasterEgg.Frob): recorded, 50 skill points, gone.
    if crate::tnmeggs::is_egg(&a.class) {
        let msg = crate::tnmeggs::frob(&a.props);
        crate::classic_hud::client_message(&msg);
        let actor = blockers.list[b].actor;
        crate::scriptworld::mark_hidden(actor, true);
        crate::scriptworld::push(crate::scriptworld::ActorReq::Destroy(crate::scriptworld::ActorSel::tag(&format!(
            "#actor{actor}"
        ))));
        return;
    }
    // The Nameless Mod's music CDs (CollectableCD.Frob): their songs unlocked for the music player, the CD gone.
    if crate::tnmmode::active() && crate::classtree::is_a(&a.class, "CollectableCD") {
        let props = a.props.clone();
        crate::jukebox::frob_cd(&mut cx.assets, &props);
        let actor = blockers.list[b].actor;
        crate::scriptworld::mark_hidden(actor, true);
        crate::scriptworld::push(crate::scriptworld::ActorReq::Destroy(crate::scriptworld::ActorSel::tag(&format!("#actor{actor}"))));
        return;
    }
    // The Nameless Mod's accessory boxes and coat bags: the look is unlocked for the new-game screen, for good.
    if crate::tnmlook::is_accessory(&a.class) {
        let kind = match find(&a.props, "AccessoryType") {
            Some(Value::Byte(k)) => *k,
            _ => 0,
        };
        crate::tnmlook::unlock_accessory(&a.class, kind);
        if let Some(Value::Str(m)) = a.props.iter().find(|p| p.name.eq_ignore_ascii_case("aquisitionmsg") && p.index == kind as u32).map(|p| &p.value) {
            crate::classic_hud::client_message(m);
        }
        let actor = blockers.list[b].actor;
        crate::scriptworld::mark_hidden(actor, true);
        crate::scriptworld::push(crate::scriptworld::ActorReq::Destroy(crate::scriptworld::ActorSel::tag(&format!("#actor{actor}"))));
        return;
    }
    // The Nameless Mod's powerups (QuadDamage / RingofShadows.Frob).
    if crate::tnmpower::is_powerup(&a.class) {
        crate::tnmpower::take(cx.level, blockers.list[b].actor);
        return;
    }
    // Augmentique's outfit boxes (OutfitSpawner.Frob -> SpawnerPickup, then the box goes).
    if crate::augmentique::is_spawner(&a.class) {
        if let Some(msg) = crate::augmentique::spawner_pickup(&a.props) {
            crate::classic_hud::client_message(&msg);
        }
        let tag = crate::devices::name_prop(&a.props, "Tag");
        crate::scriptworld::push(crate::scriptworld::ActorReq::Destroy(crate::scriptworld::ActorSel::tag(&tag)));
        return;
    }
    // Multiplayer ammo crates (AmmoCrate.Frob): every weapon carried is topped up to its pickup amount.
    if a.class.eq_ignore_ascii_case("ammocrate") {
        let msg = crate::deathmatch::restock(&mut cx.inv.0, &mut cx.assets.classes);
        crate::classic_hud::client_message(&msg);
        let at = blockers.list[b].center;
        crate::sound::play("DeusExSounds.Generic.WeaponPickup", at, 0.5 + crate::sound::frand() * 0.25, 256.0, 0.95 + crate::sound::frand() * 0.1);
        return;
    }
    // Modern (overwatch.rs): a security computer is an Overwatch seat.
    let multitool = cx.weapons.held.as_ref().is_some_and(|h| h.stats.class == "Multitool");
    if crate::overwatch::intercept(blockers.list[b].actor, &a.class, multitool, &mut cx.hud) {
        return;
    }
    // Computers and ATMs log you in (Computers.Frob / ATM.Frob).
    if crate::computers::is_terminal(&a.class) {
        crate::computers::frob(blockers.list[b].actor);
        return;
    }
    // The Nameless Mod's readables (TNMInformationDevices.Frob: books, magazines, datacubes, papers).
    if unreal_pkg::tnm::active().is_some() && crate::classtree::is_a(&a.class, "TNMInformationDevices") {
        frob_tnm_readable(cx, b, info);
        return;
    }
    // Datacubes and other readables show their text (InformationDevices.Frob).
    if crate::classtree::is_a(&a.class, "InformationDevices") || find(&a.props, "textTag").is_some() {
        let assets = &mut cx.assets;
        let tag = crate::devices::name_prop(&a.props, "textTag");
        // Modern (killphrase.rs): the match's own datacubes.
        if let Some(text) = crate::killphrase::cube_text(&tag) {
            info.show_text(b, &text);
            return;
        }
        let str_p = |k: &str, d: &str| match find(&a.props, k) {
            Some(unreal_pkg::props::Value::Str(v)) => v.clone(),
            _ => d.to_string(),
        };
        let package = str_p("TextPackage", "DeusExText");
        let no_text = str_p("msgNoText", "There's nothing interesting to read");
        let image_label = str_p("ImageLabel", "[Image: %s]");
        let added = str_p("AddedToDatavaultLabel", "Image %s added to DataVault");
        let image_class = match find(&a.props, "imageClass") {
            Some(unreal_pkg::props::Value::Path(p)) => p.rsplit('.').next().map(str::to_string),
            _ => None,
        };
        let image = image_class.map(|c| {
            let d = assets.classes.defaults(&c);
            let desc = match find(&d, "imageDescription") {
                Some(unreal_pkg::props::Value::Str(v)) => v.clone(),
                _ => c.clone(),
            };
            (c, desc)
        });
        let vault = matches!(find(&a.props, "bAddToVault"), Some(unreal_pkg::props::Value::Bool(true)));
        let system = assets.lib.system_dir().to_path_buf();
        match info.frob(
            &system,
            &package,
            &tag,
            b,
            blockers.list[b].center,
            image.as_ref().map(|(c, d)| (c.as_str(), d.as_str())),
            vault,
            (&image_label, &added),
        ) {
            crate::info::Frobbed::Opened(v) => {
                crate::info::note_read(&a.props);
                if let Some(v) = v {
                    crate::consys::add_vault_note(&v);
                }
            }
            crate::info::Frobbed::NoText => crate::classic_hud::client_message(&no_text),
            _ => {}
        }
        return;
    }
    if crate::fixtures::is_fixture(&a.class) {
        crate::fixtures::frob(b);
        crate::netplay::frob_fixture(blockers.list[b].actor);
    }
    if tool.is_none() && crate::devices::is_reader(&a.class) {
        let d = cx.assets.classes.defaults("Trestkon");
        let t = |n: &str| match find(&d, n) {
            Some(unreal_pkg::props::Value::Str(v)) => v.clone(),
            _ => String::new(),
        };
        let texts = [
            t("querypurchasewindowtitle"),
            t("querypurchasewindowtext"),
            t("purchasedmessage"),
            t("notpurchasedmessage"),
            t("cantpurchasemessage"),
        ];
        let alarm_off = crate::tnmach::shop_alarm_off();
        crate::devices::frob_reader(b, &a.props, texts, alarm_off, hacking, events);
        return;
    }
    if let Some(msg) =
        crate::devices::frob_device(b, &a.props, &a.class, tool, hacking, events)
    {
        cx.hud.text = msg;
        cx.hud.time_left = 2.0;
    }
}

/// Take a weapon (with `rounds` of its ammo). If it is already owned, only the ammo is taken, as Deus Ex does.
/// Picking up a weapon: one you already carry gives you its rounds (on its ammo type) and the ammo pickup message.
/// The original also keeps the better of each mod and stat between the two copies; no map places a weapon with
/// mods of its own and pawns' weapons carry none, so that never changes anything here.
/// uc: DeusExWeapon.HandlePickupQuery (deviation: no mod merge - nothing in the game carries one)
pub fn give_weapon(
    inv: &mut Inventory,
    class: &str,
    p: &[Property],
    rounds: u32,
    assets: &mut crate::weapons::RuntimeAssets,
) -> Option<String> {
    // (Legendary: the class's roll first, so Shrunken already sizes the item.)
    if crate::legendary::on() {
        crate::legendary::acquire(&mut assets.classes, class, crate::legendary::mission(), None);
    }
    let ammo = match find(p, "AmmoName") {
        Some(Value::Path(a)) if !a.ends_with("AmmoNone") => {
            Some(a.rsplit('.').next().unwrap_or("").to_string())
        }
        _ => None,
    };
    let owned = inv.items.iter().any(|i| i.def.class == class);
    if let Some(a) = &ammo {
        if rounds > 0 {
            match inv.ammo.iter_mut().find(|x| &x.0 == a) {
                Some(x) => x.1 += rounds,
                None => inv.ammo.push((a.clone(), rounds)),
            }
        }
    }
    if owned {
        let a = ammo?;
        let d = assets.classes.defaults(&a);
        let of = |p: &[Property], n: &str| match find(p, n) {
            Some(Value::Str(v)) => v.clone(),
            _ => String::new(),
        };
        // A second LAM or throwing knife: its ammo has no name of its own.
        let from: &[Property] = if unnamed(&of(&d, "ItemName")) { p } else { &d };
        let s = |n: &str| of(from, n);
        return Some(format!(
            "{} {} {}",
            s("PickupMessage"),
            s("ItemArticle"),
            s("ItemName")
        ));
    }
    inv.pick_up(&item_def(class, p), 1)
}

#[derive(Component)]
#[allow(dead_code)]
pub struct BeltSlot(pub usize);
#[derive(Component)]
pub struct BeltIcon(pub usize);
#[derive(Component)]
pub struct BeltLabel(pub usize);
#[derive(Component)]
pub struct CreditsText;

pub fn spawn_belt_ui(commands: &mut Commands) {
    // Superseded by the original object belt (classic_hud.rs); kept hidden for the inventory sync.
    let root = commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                right: Val::Px(12.0),
                bottom: Val::Px(12.0),
                flex_direction: FlexDirection::Row,
                column_gap: Val::Px(4.0),
                ..default()
            },
            Visibility::Hidden,
        ))
        .id();
    for slot in [1usize, 2, 3, 4, 5, 6, 7, 8, 9, 0] {
        let cell = commands
            .spawn((
                Node {
                    width: Val::Px(54.0),
                    height: Val::Px(58.0),
                    flex_direction: FlexDirection::Column,
                    align_items: AlignItems::Center,
                    border: UiRect::all(Val::Px(1.0)),
                    ..default()
                },
                BackgroundColor(Color::srgba(0.05, 0.06, 0.08, 0.6)),
                BorderColor::all(Color::srgba(0.6, 0.65, 0.7, 0.5)),
                BeltSlot(slot),
            ))
            .id();
        let num = commands
            .spawn((
                Text::new(format!("{slot}")),
                TextFont {
                    font_size: bevy::text::FontSize::Px(10.0),
                    ..default()
                },
                TextColor(Color::srgb(0.8, 0.8, 0.8)),
            ))
            .id();
        let icon = commands
            .spawn((
                Node {
                    width: Val::Px(42.0),
                    height: Val::Px(36.0),
                    ..default()
                },
                ImageNode::default(),
                Visibility::Hidden,
                BeltIcon(slot),
            ))
            .id();
        let label = commands
            .spawn((
                Text::new(""),
                TextFont {
                    font_size: bevy::text::FontSize::Px(8.0),
                    ..default()
                },
                TextColor(Color::srgb(0.85, 0.85, 0.85)),
                BeltLabel(slot),
            ))
            .id();
        commands.entity(cell).add_children(&[num, icon, label]);
        commands.entity(root).add_child(cell);
    }
    commands.spawn((
        Text::new(""),
        TextFont {
            font_size: bevy::text::FontSize::Px(14.0),
            ..default()
        },
        TextColor(Color::srgb(0.9, 0.9, 0.7)),
        Node {
            position_type: PositionType::Absolute,
            right: Val::Px(14.0),
            bottom: Val::Px(76.0),
            ..default()
        },
        CreditsText,
    ));
}

/// Keep the belt in sync with the inventory; icons come from the game's own UI package.
#[allow(clippy::too_many_arguments)]
pub fn belt_ui(
    inv: Res<PlayerInventory>,
    root: Res<GameRoot>,
    mut images: ResMut<Assets<Image>>,
    mut icon_cache: Local<HashMap<String, Option<Handle<Image>>>>,
    mut lib: Local<Option<dx_level::TexLib>>,
    mut icons: Query<(&BeltIcon, &mut ImageNode, &mut Visibility)>,
    mut labels: Query<(&BeltLabel, &mut Text), Without<CreditsText>>,
    mut credits: Single<&mut Text, With<CreditsText>>,
) {
    let _prof = crate::prof::scope("pickups::belt_ui");
    if !inv.is_changed() {
        return;
    }
    let lib = lib.get_or_insert_with(|| dx_level::TexLib::new(&root.0));
    for (slot, mut img, mut vis) in &mut icons {
        let item = inv.0.belt[slot.0].and_then(|i| inv.0.items.get(i));
        let handle = item.and_then(|it| it.def.icon.clone()).and_then(|p| {
            icon_cache
                .entry(p.clone())
                .or_insert_with(|| {
                    let t = lib.load_image_masked(&p)?;
                    let mut im = Image::new(
                        Extent3d {
                            width: t.width,
                            height: t.height,
                            depth_or_array_layers: 1,
                        },
                        TextureDimension::D2,
                        t.mips[0].clone(),
                        TextureFormat::Rgba8UnormSrgb,
                        RenderAssetUsages::RENDER_WORLD,
                    );
                    im.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor::linear());
                    Some(images.add(im))
                })
                .clone()
        });
        match handle {
            Some(h) => {
                img.image = h;
                vis.set_if_neq(Visibility::Inherited);
            }
            None => *vis = Visibility::Hidden,
        }
    }
    for (slot, mut text) in &mut labels {
        let item = inv.0.belt[slot.0].and_then(|i| inv.0.items.get(i));
        text.0 = match item {
            Some(it) if it.count > 1 => format!("{} ({})", it.def.belt_name, it.count),
            Some(it) => it.def.belt_name.clone(),
            None => String::new(),
        };
    }
    // The classic HUD has no credits readout (they show in the inventory screen); the stand-in label stays empty.
    credits.0 = String::new();
}

/// A decoration that frobbing uses (not a pawn): a hackable device, a fixture, an outfit box, a terminal, or
/// something with an Event or text to show.
pub fn device_like(a: &dx_level::actors::ActorInfo) -> bool {
    let p = &a.props;
    find(p, "GroundSpeed").is_none()
        && (crate::devices::is_hackable(p)
            || crate::fixtures::is_fixture(&a.class)
            || crate::augmentique::is_spawner(&a.class)
            || crate::tnmpower::is_powerup(&a.class)
            || crate::tnmlook::is_accessory(&a.class)
            || (crate::tnmmode::active() && crate::classtree::is_a(&a.class, "CollectableCD"))
            || a.class.eq_ignore_ascii_case("ammocrate")
            || crate::computers::is_terminal(&a.class)
            || !crate::devices::name_prop(p, "Event").is_empty()
            || !crate::devices::name_prop(p, "textTag").is_empty())
}
