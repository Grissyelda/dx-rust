//! What a map's zones say: the BSP splits a level into zones, and a ZoneInfo actor in one sets its rules - water, pain,
//! gravity, currents, ambient light, echo, which sky room it looks out on, how fast its panning textures run.

use super::*;
use unreal_pkg::classes::ClassDb;

/// Everything read per zone (each list by BSP zone number).
pub(crate) struct Zones {
    pub sky_loc: Option<[f32; 3]>,
    /// The zones that are sky rooms, and each one's actor location (the first SkyZoneInfo's room first).
    pub sky_zones: Vec<usize>,
    pub sky_rooms: Vec<(usize, [f32; 3])>,
    /// Which sky room each zone looks out on.
    pub sky_room: Vec<u8>,
    pub pan: Vec<[f32; 2]>,
    pub water: Vec<Option<f32>>,
    pub pain: Vec<Option<(f32, String)>>,
    pub rules: Vec<ZoneRule>,
    pub ambient: Vec<[f32; 3]>,
    pub echo: Vec<Option<ZoneEcho>>,
}

impl Zones {
    pub fn read(pkg: &Package, model: &objects::Model, classes: &mut ClassDb) -> Zones {
        let sky_loc = find_sky_location(pkg);
        let (sky_zones, sky_rooms, sky_room) = sky(pkg, model, sky_loc);
        Zones {
            sky_loc,
            sky_zones,
            sky_rooms,
            sky_room,
            pan: pan(pkg, model, classes),
            water: water(pkg, model, classes),
            pain: pain(pkg, model, classes),
            rules: rules(pkg, model, classes),
            ambient: ambient(pkg, model, classes),
            echo: echo(pkg, model, classes),
        }
    }

    /// The sky room a sky zone is.
    pub fn room_of(&self, z: usize) -> u8 {
        self.sky_rooms.iter().position(|r| r.0 == z).unwrap_or(0) as u8
    }
}

/// The sky rooms: their zones, each with its actor's location, and which one every zone looks out on.
#[allow(clippy::type_complexity)]
fn sky(pkg: &Package, model: &objects::Model, sky_loc: Option<[f32; 3]>) -> (Vec<usize>, Vec<(usize, [f32; 3])>, Vec<u8>) {
    // The BSP zones whose ZoneInfo is a SkyZoneInfo: faces seen from inside them are the sky room.
    let sky_zones: Vec<usize> = model
        .zone_actors
        .iter()
        .enumerate()
        .filter(|(_, &za)| za > 0 && pkg.exports.get(za as usize - 1).is_some_and(|e| pkg.class_name(e.class_index) == "SkyZoneInfo"))
        .map(|(i, _)| i)
        .collect();
    // Several sky rooms: each SkyZoneInfo zone's actor location; the room of the first SkyZoneInfo (sky_loc) first.
    let actor_props = |za: i32| -> Vec<props::Property> {
        let Some(e) = pkg.exports.get(za as usize - 1) else { return Vec::new() };
        let mut r = Reader::new(pkg.export_data(e), 0);
        if e.flags & props::RF_HAS_STACK != 0 && props::skip_state_frame(&mut r).is_err() {
            return Vec::new();
        }
        props::read_properties(pkg, &mut r).unwrap_or_default()
    };
    let mut sky_room_list: Vec<(usize, [f32; 3])> = sky_zones
        .iter()
        .map(|&z| {
            let loc = match props::find(&actor_props(model.zone_actors[z]), "Location") {
                Some(Value::Vector(l)) => *l,
                _ => [0.0; 3],
            };
            (z, loc)
        })
        .collect();
    if let Some(c) = sky_loc {
        sky_room_list.sort_by_key(|r| r.1 != c);
    }
    let room_of_zone = |z: usize| sky_room_list.iter().position(|r| r.0 == z).unwrap_or(0) as u8;
    let zone_sky_room: Vec<u8> = model
        .zone_actors
        .iter()
        .map(|&za| {
            if za <= 0 || sky_room_list.len() < 2 {
                return 0;
            }
            let Some(e) = pkg.exports.get(za as usize - 1) else { return 0 };
            if !pkg.class_name(e.class_index).eq_ignore_ascii_case("MultiSkyZoneInfo") {
                return 0;
            }
            match props::find(&actor_props(za), "MasterSkyZoneInfo") {
                Some(Value::Object(m)) if *m > 0 => model
                    .zone_actors
                    .iter()
                    .position(|&x| x == *m)
                    .map_or(0, room_of_zone),
                _ => 0,
            }
        })
        .collect();
    (sky_zones, sky_room_list, zone_sky_room)
}

/// How fast panning textures run in each zone.
fn pan(pkg: &Package, model: &objects::Model, classes: &mut ClassDb) -> Vec<[f32; 2]> {
    // Per-zone texture pan speeds (zone 0 / no actor: ZoneInfo defaults of 1.0).
    model
        .zone_actors
        .iter()
        .map(|&za| {
            if za <= 0 {
                return [1.0, 1.0];
            }
            let Some(e) = pkg.exports.get(za as usize - 1) else { return [1.0, 1.0] };
            let ps = classes.actor_properties(pkg, e).unwrap_or_default();
            let g = |n: &str| match props::find(&ps, n) {
                Some(Value::Float(v)) => *v,
                _ => 1.0,
            };
            [g("TexUPanSpeed"), g("TexVPanSpeed")]
        })
        .collect()
}

/// Water zones: their fluid friction.
fn water(pkg: &Package, model: &objects::Model, classes: &mut ClassDb) -> Vec<Option<f32>> {
    model
        .zone_actors
        .iter()
        .map(|&za| {
            if za <= 0 {
                return None;
            }
            let e = pkg.exports.get(za as usize - 1)?;
            let ps = classes.actor_properties(pkg, e).unwrap_or_default();
            let water = pkg.class_name(e.class_index) == "WaterZone" || matches!(props::find(&ps, "bWaterZone"), Some(Value::Bool(true)));
            if !water {
                return None;
            }
            Some(match props::find(&ps, "ZoneFluidFriction") {
                Some(Value::Float(v)) => *v,
                _ => 1.2,
            })
        })
        .collect()
}

/// Pain zones: damage a second and its kind.
fn pain(pkg: &Package, model: &objects::Model, classes: &mut ClassDb) -> Vec<Option<(f32, String)>> {
    model
        .zone_actors
        .iter()
        .map(|&za| {
            if za <= 0 {
                return None;
            }
            let e = pkg.exports.get(za as usize - 1)?;
            let ps = classes.actor_properties(pkg, e).unwrap_or_default();
            if !matches!(props::find(&ps, "bPainZone"), Some(Value::Bool(true))) {
                return None;
            }
            let dps = match props::find(&ps, "DamagePerSec") {
                Some(Value::Int(v)) => *v as f32,
                _ => 0.0,
            };
            let ty = match props::find(&ps, "DamageType") {
                Some(Value::Name(n)) => n.clone(),
                _ => String::new(),
            };
            Some((dps, ty))
        })
        .collect()
}

/// The rest of a zone's rules, warps included.
fn rules(pkg: &Package, model: &objects::Model, classes: &mut ClassDb) -> Vec<ZoneRule> {
    model
        .zone_actors
        .iter()
        .map(|&za| {
            if za <= 0 {
                return ZoneRule::default();
            }
            let Some(e) = pkg.exports.get(za as usize - 1) else { return ZoneRule::default() };
            let ps = classes.actor_properties(pkg, e).unwrap_or_default();
            let b = |k: &str| matches!(props::find(&ps, k), Some(Value::Bool(true)));
            let name = |k: &str| match props::find(&ps, k) {
                Some(Value::Name(n)) if !n.eq_ignore_ascii_case("None") => n.clone(),
                _ => String::new(),
            };
            let vel = match props::find(&ps, "ZoneVelocity") {
                Some(Value::Vector(v)) => *v,
                _ => [0.0; 3],
            };
            ZoneRule {
                export: za,
                tag: name("Tag"),
                pain: b("bPainZone"),
                dps: match props::find(&ps, "DamagePerSec") {
                    Some(Value::Int(v)) => *v as f32,
                    _ => 0.0,
                },
                damage_type: name("DamageType"),
                kill: b("bKillZone"),
                neutral: b("bNeutralZone"),
                velocity: vel,
                player_event: name("ZonePlayerEvent"),
                no_inventory: b("bNoInventory"),
                no_oxygen: b("bNoOxygen"),
                class: pkg.class_name(e.class_index).to_string(),
                gravity: match props::find(&ps, "ZoneGravity") {
                    Some(Value::Vector(v)) => *v,
                    _ => [0.0, 0.0, -950.0],
                },
                props: if matches!(pkg.class_name(e.class_index), "ZoneInfo" | "WaterZone" | "SkyZoneInfo" | "LevelInfo" | "DeusExLevelInfo" | "WarpZoneInfo") {
                    Vec::new()
                } else {
                    ps.clone()
                },
                warp: (pkg.class_name(e.class_index) == "WarpZoneInfo"
                    || matches!(props::find(&ps, "OtherSideURL"), Some(Value::Str(_))))
                .then(|| {
                    let other = match props::find(&ps, "OtherSideURL") {
                        Some(Value::Str(v)) => v.clone(),
                        _ => String::new(),
                    };
                    let mut f = [0.0f32; 12];
                    if let Some(Value::Struct(_, bytes)) = props::find(&ps, "WarpCoords") {
                        for (k, c) in bytes.chunks_exact(4).take(12).enumerate() {
                            f[k] = f32::from_le_bytes([c[0], c[1], c[2], c[3]]);
                        }
                    }
                    let mut destinations: Vec<(u32, String)> = ps
                        .iter()
                        .filter(|p| p.name.eq_ignore_ascii_case("Destinations"))
                        .filter_map(|p| match &p.value {
                            Value::Str(s) => Some((p.index, s.clone())),
                            _ => None,
                        })
                        .collect();
                    destinations.sort_by_key(|x| x.0);
                    WarpZone {
                        tag: name("Tag"),
                        destinations: destinations.into_iter().map(|x| x.1).collect(),
                        this_tag: name("ThisTag"),
                        other,
                        origin: [f[0], f[1], f[2]],
                        axes: [[f[3], f[4], f[5]], [f[6], f[7], f[8]], [f[9], f[10], f[11]]],
                    }
                }),
            }
        })
        .collect()
}

fn ambient(pkg: &Package, model: &objects::Model, classes: &mut ClassDb) -> Vec<[f32; 3]> {
    // Zone ambient light (ZoneInfo AmbientBrightness / Hue / Saturation; the level's own LevelInfo for zone 0),
    // which the engine starts every lightmap texel from.
    let level_info = pkg.exports.iter().find(|e| pkg.class_name(e.class_index) == "LevelInfo");
    let ambient_of = |ps: &[props::Property]| -> [f32; 3] {
        let b = |n: &str| match props::find(ps, n) {
            Some(Value::Byte(v)) => Some(*v),
            _ => None,
        };
        let br = b("AmbientBrightness").unwrap_or(0) as f32 / 255.0;
        let c = lighting::hsv_white(b("AmbientHue").unwrap_or(0), b("AmbientSaturation").unwrap_or(255));
        [c[0] * br, c[1] * br, c[2] * br]
    };
    let level_ambient = level_info.and_then(|e| classes.actor_properties(pkg, e)).map(|ps| ambient_of(&ps)).unwrap_or([0.0; 3]);
    model
        .zone_actors
        .iter()
        .map(|&za| {
            if za <= 0 {
                return level_ambient;
            }
            pkg.exports.get(za as usize - 1).and_then(|e| classes.actor_properties(pkg, e)).map(|ps| ambient_of(&ps)).unwrap_or(level_ambient)
        })
        .collect()
}

fn echo(pkg: &Package, model: &objects::Model, classes: &mut ClassDb) -> Vec<Option<ZoneEcho>> {
    let level_info = pkg.exports.iter().find(|e| pkg.class_name(e.class_index) == "LevelInfo");
    // Reverb zones (ZoneInfo bReverbZone): Delay / Gain taps, MasterGain, CutoffHz.
    model
        .zone_actors
        .iter()
        .map(|&za| {
            let ps = if za <= 0 {
                level_info.and_then(|e| classes.actor_properties(pkg, e))?
            } else {
                pkg.exports.get(za as usize - 1).and_then(|e| classes.actor_properties(pkg, e))?
            };
            if !matches!(props::find(&ps, "bReverbZone"), Some(Value::Bool(true))) {
                return None;
            }
            let mut e = ZoneEcho { delays: [0; 6], gains: [0; 6], master: 100, cutoff_hz: 6000 };
            for p in &ps {
                let i = p.index as usize;
                match (p.name.as_str(), &p.value) {
                    ("Delay", Value::Byte(v)) if i < 6 => e.delays[i] = *v,
                    ("Gain", Value::Byte(v)) if i < 6 => e.gains[i] = *v,
                    ("MasterGain", Value::Byte(v)) => e.master = *v,
                    ("CutoffHz", Value::Int(v)) => e.cutoff_hz = *v,
                    _ => {}
                }
            }
            Some(e)
        })
        .collect()
}
