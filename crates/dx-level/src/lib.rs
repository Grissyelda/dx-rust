//! Builds a renderable level from a Deus Ex map and the user's texture packages.
//!
//! This crate is engine-agnostic: it produces plain vertex/index arrays and RGBA mip chains in
//! Bevy-style coordinates (Y up, meters), which a renderer can upload directly.
//!
//! Unreal units are converted at `METERS_PER_UNIT`. Deus Ex uses 16 units per foot, so one unit is
//! about 1.9 cm and a 1.8 m character is roughly 95 units tall.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use unreal_pkg::objects::{self, pf, Palette, Texture};
use unreal_pkg::props::{self, Value};
use unreal_pkg::{Package, Reader};

pub mod background;
pub mod etc;
pub mod alias;
pub mod collision;
pub mod conversations;
pub mod actors;
pub mod lighting;
pub mod emissive;
pub mod bounce;
pub mod movers;
pub mod nav;
pub mod firetex;
pub mod watertex;
pub mod skincolor;
pub mod dds;
pub mod relief;
pub mod tjunc;
mod faces;
pub mod fine;
pub mod floods;
pub mod street;
pub mod windows;
mod zones;

pub const METERS_PER_UNIT: f32 = 1.0 / 52.5;

/// Convert an Unreal position (X, Y, Z-up, left-handed) to Bevy space (X, Y-up, Z) in meters.
pub fn ue_to_bevy(p: [f32; 3]) -> [f32; 3] {
    [p[0] * METERS_PER_UNIT, p[2] * METERS_PER_UNIT, p[1] * METERS_PER_UNIT]
}

/// Inverse of `ue_to_bevy`.
pub fn bevy_to_ue(p: [f32; 3]) -> [f32; 3] {
    [p[0] / METERS_PER_UNIT, p[2] / METERS_PER_UNIT, p[1] / METERS_PER_UNIT]
}

/// How a surface should be blended when drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SurfaceClass {
    Opaque,
    /// Color-keyed transparency (palette index 0 is transparent).
    Masked,
    Translucent,
    /// Water-like translucent surface (drawn with alpha blending).
    Water,
    /// Multiplies what is behind it (Unreal STY_Modulated / PF_Modulated), e.g. sunglasses lenses.
    Modulated,
}

/// One texture with its full mip chain, decoded to RGBA8.
#[derive(Debug, Clone)]
pub struct TextureImage {
    pub name: String,
    pub width: u32,
    pub height: u32,
    /// Mip 0 first. Each entry is `w * h * 4` bytes for that level (RGBA8), or with `bc1` the level's DXT1 blocks
    /// as stored (8 bytes per 4 x 4 block), handed to the GPU still compressed.
    pub mips: Vec<Vec<u8>>,
    pub bc1: bool,
    /// The mips are DXT5 (BC3) blocks as stored (16 bytes per 4 x 4 block): DDS override packs.
    pub bc3: bool,
}

impl TextureImage {
    /// Has see-through texels (alpha 0): RGBA with a zero alpha, or DXT1 blocks in 3-colour mode using index 3.
    pub fn has_alpha_holes(&self) -> bool {
        let Some(m) = self.mips.first() else { return false };
        if self.bc3 {
            m.chunks_exact(16).any(|b| b[0] == 0 || b[1] == 0)
        } else if self.bc1 {
            bc1_has_holes(m)
        } else {
            m.chunks_exact(4).any(|p| p[3] == 0)
        }
    }
}

/// DXT1 blocks that decode to transparent texels (colour0 <= colour1 and an index of 3).
pub fn bc1_has_holes(blocks: &[u8]) -> bool {
    blocks.chunks_exact(8).any(|b| {
        let c0 = u16::from_le_bytes([b[0], b[1]]);
        let c1 = u16::from_le_bytes([b[2], b[3]]);
        if c0 > c1 {
            return false;
        }
        let idx = u32::from_le_bytes([b[4], b[5], b[6], b[7]]);
        (0..16).any(|k| (idx >> (k * 2)) & 3 == 3)
    })
}

/// The GPU takes DXT1 (BC1) textures as they are stored (set by the viewer when the device supports BC formats):
/// no decoding at load time and an eighth of the video memory of RGBA8.
static BC1_OK: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn set_bc1_supported(on: bool) {
    BC1_OK.store(on, std::sync::atomic::Ordering::Relaxed);
}

pub fn bc1_supported() -> bool {
    BC1_OK.load(std::sync::atomic::Ordering::Relaxed)
}

/// A DXT1 texture's mip chain as BC1 blocks: mip 0 a multiple of 4 on both sides, each level the right size;
/// the chain stops at the first level that doesn't fit. None for other formats or sizes.
fn bc1_mips(tex: &Texture) -> Option<Vec<Vec<u8>>> {
    if tex.format != unreal_pkg::objects::tex_format::DXT1 {
        return None;
    }
    let (w0, h0) = (tex.width() as usize, tex.height() as usize);
    if w0 == 0 || h0 == 0 || w0 % 4 != 0 || h0 % 4 != 0 || w0 > 8192 || h0 > 8192 {
        return None;
    }
    let mut out = Vec::new();
    for (k, m) in tex.mips.iter().enumerate() {
        let (w, h) = ((w0 >> k).max(1), (h0 >> k).max(1));
        if m.width as usize != w || m.height as usize != h {
            break;
        }
        let need = w.div_ceil(4) * h.div_ceil(4) * 8;
        if m.data.len() < need {
            break;
        }
        out.push(m.data[..need].to_vec());
    }
    (!out.is_empty()).then_some(out)
}

/// All triangles sharing one texture and blend class.
#[derive(Debug, Clone)]
pub struct Batch {
    /// Index into `Level::textures`; `None` draws with the placeholder material.
    pub texture: Option<usize>,
    pub class: SurfaceClass,
    /// True for geometry in the sky room (drawn as a distant backdrop around the camera).
    pub sky: bool,
    /// Which sky room (index into Level::sky_rooms) a sky face belongs to.
    pub sky_room: u8,
    /// Texture scroll in UV units per second (from PF_AutoUPan/PF_AutoVPan and the zone's pan speed).
    pub uv_scroll: [f32; 2],
    /// PF_Mirrored: the face's plane in Bevy space (unit normal, distance in meters along it), for a reflection.
    pub mirror: Option<[f32; 4]>,
    /// Water drawn solid (a zone-portal water sheet without PF_Translucent, like Battery Park's harbour): you
    /// can't see below it from above.
    pub water_opaque: bool,
    /// A translucent / modulated face without PF_TwoSided: seen only from its front, like the original's (from
    /// inside the intro's clone tank its far side isn't drawn).
    pub one_sided: bool,
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub uvs: Vec<[f32; 2]>,
    /// Lightmap atlas coordinates (second UV set).
    pub uvs1: Vec<[f32; 2]>,
    /// Per-vertex lighting (linear RGBA) for meshes lit like Unreal actors; empty for lightmapped BSP.
    pub colors: Vec<[f32; 4]>,
    /// Lightmapped BSP: each vertex's surface's three strongest lights for remastered lighting
    /// (`lighting::Baked::light_ids`: index + 1 into `Atlas::lights`, 0.5 = none).
    pub light_ids: Vec<[f32; 4]>,
    pub indices: Vec<u32>,
}

#[derive(Debug, Clone)]
pub struct PlayerStart {
    /// Bevy-space position in meters.
    pub position: [f32; 3],
    /// Yaw in radians (0 = looking along +Unreal X).
    pub yaw: f32,
}

#[derive(Debug, Default, Clone)]
pub struct LevelStats {
    pub nodes: usize,
    pub triangles: usize,
    /// Faces drawn as a fan round their centre for a neighbour's vertex on an edge (tjunc.rs).
    pub tjunction_faces: usize,
    pub textures: usize,
    /// Faces whose texture isn't there, and which textures those are.
    pub missing_textures: usize,
    pub missing_names: std::collections::BTreeSet<String>,
    pub skipped_invisible: usize,
    pub skipped_backdrop: usize,
    pub actors: usize,
}

/// A reverb zone's echo (ZoneInfo: Delay[6] / Gain[6] bytes, MasterGain, CutoffHz).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ZoneEcho {
    pub delays: [u8; 6],
    pub gains: [u8; 6],
    pub master: u8,
    pub cutoff_hz: i32,
}

/// One BSP zone's ZoneInfo rules.
#[derive(Clone, Debug, Default)]
pub struct ZoneRule {
    /// The zone actor (ActorInfo::export; 0: the zone is the level's own).
    pub export: i32,
    pub tag: String,
    /// bPainZone at the start.
    pub pain: bool,
    pub dps: f32,
    pub damage_type: String,
    pub kill: bool,
    pub neutral: bool,
    pub velocity: [f32; 3],
    pub player_event: String,
    pub no_inventory: bool,
    /// The Nameless Mod's tnmzoneinfo bNoOxygen: no air to breathe here (the space station).
    pub no_oxygen: bool,
    /// A WarpZoneInfo: what walks in comes out of the zone whose ThisTag is this one's OtherSideURL.
    pub warp: Option<WarpZone>,
    /// The zone actor's class and ZoneGravity, and (for classes of a mod) its whole property list.
    pub class: String,
    pub gravity: [f32; 3],
    pub props: Vec<props::Property>,
}

/// WarpZoneInfo: its ThisTag, OtherSideURL (a tag in this map) and WarpCoords (origin and axes, saved by the editor).
#[derive(Debug, Clone, Default)]
pub struct WarpZone {
    /// The zone actor's Tag (what triggers it) and its Destinations (Trigger steps OtherSideURL through them).
    pub tag: String,
    pub destinations: Vec<String>,
    pub this_tag: String,
    pub other: String,
    pub origin: [f32; 3],
    pub axes: [[f32; 3]; 3],
}

impl WarpZone {
    /// UnWarp: a world point into the zone's warp space.
    pub fn unwarp_point(&self, p: [f64; 3]) -> [f64; 3] {
        let d = [p[0] - self.origin[0] as f64, p[1] - self.origin[1] as f64, p[2] - self.origin[2] as f64];
        self.unwarp_vector(d)
    }
    pub fn unwarp_vector(&self, v: [f64; 3]) -> [f64; 3] {
        let dot = |a: [f32; 3]| v[0] * a[0] as f64 + v[1] * a[1] as f64 + v[2] * a[2] as f64;
        [dot(self.axes[0]), dot(self.axes[1]), dot(self.axes[2])]
    }
    /// Warp: a point in warp space back out into the world on this side.
    pub fn warp_point(&self, l: [f64; 3]) -> [f64; 3] {
        let v = self.warp_vector(l);
        [v[0] + self.origin[0] as f64, v[1] + self.origin[1] as f64, v[2] + self.origin[2] as f64]
    }
    pub fn warp_vector(&self, l: [f64; 3]) -> [f64; 3] {
        let mut out = [0.0; 3];
        for (k, a) in self.axes.iter().enumerate() {
            for c in 0..3 {
                out[c] += a[c] as f64 * l[k];
            }
        }
        out
    }
}

#[derive(Debug, Clone)]
pub struct Level {
    pub name: String,
    pub textures: Vec<TextureImage>,
    pub batches: Vec<Batch>,
    /// Street Detail's cables (street.rs), strung by dxview.
    pub cables: Vec<street::Cable>,
    pub player_start: Option<PlayerStart>,
    /// Placed mesh actors (decorations, pickups, characters) in actor-local space.
    pub mesh_actors: Vec<actors::MeshActor>,
    /// Doors, lifts and other movers.
    pub movers: Vec<movers::MoverInfo>,
    /// Static lights (for lighting actors).
    pub lights: Vec<lighting::LightInfo>,
    /// Lights drawn with a corona (bCorona + Skin): position, texture path, colour, DrawScale.
    pub coronas: Vec<Corona>,
    /// Faces textured from a "Ladder" texture group (Unreal units): touching one lets you climb.
    pub ladders: Vec<LadderFace>,
    /// Upward-facing BSP faces and their texture group ("Metal", "Wood", "Earth"...): footstep sounds by floor.
    pub floors: Vec<FloorFace>,
    /// Walls and ceilings (for GetWallMaterial): plane, 3D bounds, texture group.
    pub walls: Vec<WallFace>,
    pub floor_groups: Vec<String>,
    /// AmbientSound actors (looping positional sounds) and the level's music (Song path, SongSection).
    pub ambient_sounds: Vec<actors::AmbientSoundInfo>,
    pub song: Option<(String, u8)>,
    /// Every placed actor with its effective properties (class defaults + placed values).
    pub actors: Vec<actors::ActorInfo>,
    /// PickupDistributor.NanoKeyData: (ScriptedPawnTag, KeyID, Description) - nanokeys pawns carry from the start.
    pub nano_keys: Vec<(String, String, String)>,
    /// Per BSP zone: water (WaterZone / bWaterZone) and its fluid friction.
    pub zone_water: Vec<Option<f32>>,
    /// Per BSP zone: a pain zone (ZoneInfo bPainZone) - its DamagePerSec and DamageType (the training's toxic pool:
    /// 20 'Radiation').
    pub zone_pain: Vec<Option<(f32, String)>>,
    /// Per BSP zone: the ZoneInfo's rules (Tag, pain zone - also one that starts off but has DamagePerSec, since
    /// ZoneInfo.Trigger toggles bPainZone - kill zone, neutral zone, current, player event).
    pub zone_rules: Vec<ZoneRule>,
    /// Per BSP zone: open to the sky (it has fake-backdrop faces looking into the sky room; the sky room itself
    /// excluded) - where weather falls.
    pub zone_sky: Vec<bool>,
    /// Each BSP zone's ambient light (linear; dxview hands it to actors::set_zone_ambient when the level is in play).
    pub zone_ambient: Vec<[f32; 3]>,
    /// Per level texture (by index): its DetailTexture's index in `textures` and the UV scale from the surface's
    /// UVs to the detail's (surface width / detail width). Shorter than `textures` where the rest have none.
    pub texture_detail: Vec<Option<(usize, f32)>>,
    /// Each BSP zone's echo when it's a reverb zone.
    pub zone_echo: Vec<Option<ZoneEcho>>,
    /// Total area (Unreal units squared) of the faces looking into the sky room: large on outdoor maps, small where
    /// the sky only shows through a few windows.
    pub sky_area: f32,
    /// AI path network (NavigationPoints + ReachSpecs).
    pub nav: nav::NavGraph,
    /// Blocking actor cylinders (decorations, pawns), Unreal units.
    pub blockers: Vec<collision::Cylinder>,
    /// Cylinders that block pawns but not the player (BlockMonsters: bBlockActors without bBlockPlayers).
    pub monster_blocks: Vec<collision::Cylinder>,
    /// Actors (by `actors` index) whose cylinder blocks only players (BlockPlayer: bBlockPlayers without
    /// bBlockActors). Shots, projectiles, sight lines and other pawns pass through them.
    pub players_only: std::collections::HashSet<usize>,
    /// World collision (Unreal units).
    pub collision: collision::BspCollision,
    /// All surface lightmaps packed into one RGBA8 (sRGB-encoded) atlas.
    pub lightmap: Option<lighting::Atlas>,
    /// Bounce Light probes for actors (bounce::set_play when the level is put in place).
    pub bounce_probes: Option<std::sync::Arc<bounce::Probes>>,
    /// Bevy-space meters location of the sky zone, if any; sky batches are positioned in the same space.
    pub sky_origin: Option<[f32; 3]>,
    /// Every sky room's origin (Bevy-space metres; the first is `sky_origin`), and per BSP zone the room it looks
    /// into (The Nameless Mod's MultiSkyZoneInfo names its own; every other zone sees the first).
    pub sky_rooms: Vec<[f32; 3]>,
    pub zone_sky_room: Vec<u8>,
    pub bounds_min: [f32; 3],
    pub bounds_max: [f32; 3],
    pub stats: LevelStats,
    /// The map package's name table (struct properties hold names as indices into it).
    pub names: Vec<String>,
}

/// Loads texture packages lazily and decodes textures.
pub struct TexLib {
    dir: PathBuf,
    /// The game's System folder: textures embedded in code packages (mesh skins) live in `.u` files there.
    sys_dir: PathBuf,
    pkgs: HashMap<String, Option<Package>>,
    /// New Vision (an HD texture mod): its packages of the same names, opened lazily.
    hd_pkgs: HashMap<String, Option<Package>>,
    /// While set, textures come from an HD texture mod where it has them (level surfaces and mesh skins; not
    /// sprites or the UI, whose sizes come from the picture).
    pub hd_scope: bool,
    /// Textures taken from the HD texture mod so far.
    pub hd_used: usize,
    /// Textures taken from a DDS override pack so far.
    pub dds_used: usize,
    /// Texture properties read without decoding pixels: (USize, VSize, bMasked).
    info: HashMap<String, Option<(u32, u32, bool)>>,
}

impl TexLib {
    /// Texture loader for a game install (looks in `Textures/*.utx`, then `System/*.u`).
    pub fn new(game_root: &Path) -> TexLib {
        TexLib { dir: textures_dir(game_root), sys_dir: game_root.join("System"), pkgs: HashMap::new(), hd_pkgs: HashMap::new(), hd_scope: false, hd_used: 0, dds_used: 0, info: HashMap::new() }
    }

    /// A texture's size (USize / VSize) and bMasked from its properties alone - no pixels are decoded.
    pub fn info(&mut self, path: &str) -> Option<(u32, u32, bool)> {
        let key = path.to_ascii_lowercase();
        if let Some(v) = self.info.get(&key) {
            return *v;
        }
        let v = (|| {
            let (pkg_name, rest) = path.split_once('.')?;
            let pkg = self.package(pkg_name)?;
            let e = pkg.find_export_of_class(rest, "Texture")?;
            if !pkg.class_name(e.class_index).contains("Texture") {
                return None;
            }
            let (_, ps) = objects::open_object(pkg, e).ok()?;
            let ip = |n: &str| match unreal_pkg::props::find(&ps, n) {
                Some(unreal_pkg::props::Value::Int(v)) if *v > 0 => *v as u32,
                _ => 0,
            };
            let masked = matches!(unreal_pkg::props::find(&ps, "bMasked"), Some(unreal_pkg::props::Value::Bool(true)));
            Some((ip("USize"), ip("VSize"), masked))
        })();
        self.info.insert(key, v);
        v
    }

    /// A texture's width (USize) without decoding it.
    pub fn width(&mut self, path: &str) -> Option<u32> {
        match self.info(path) {
            Some((w, _, _)) if w > 0 => Some(w),
            _ => self.load(path).map(|(t, _)| t.width()),
        }
    }

    /// The game's System folder.
    pub fn system_dir(&self) -> &Path {
        &self.sys_dir
    }

    /// Decode a texture by full path (`Package.Group.Name`) with all mips.
    pub fn load_image(&mut self, path: &str) -> Option<TextureImage> {
        let (t, mips) = self.load_ext(path, false)?;
        Some(TextureImage { name: path.to_string(), width: t.width(), height: t.height(), mips, bc1: false, bc3: false })
    }

    /// A WetTexture (procedural ripples over a SourceTexture) as a still: the source picture through the wet
    /// texture's own palette. Effects such as gas clouds use these.
    pub fn load_wet(&mut self, path: &str) -> Option<TextureImage> {
        let (pkg_name, rest) = path.split_once('.')?;
        let pkg = self.package(pkg_name)?;
        let e = pkg.find_export_of_class(rest, "WetTexture")?;
        if pkg.class_name(e.class_index) != "WetTexture" {
            return None;
        }
        let wet = objects::read_texture(pkg, e).ok()?;
        let src_ref = match unreal_pkg::props::find(&wet.props, "SourceTexture") {
            Some(unreal_pkg::props::Value::Object(i)) if *i > 0 => *i,
            _ => return None,
        };
        let se = pkg.exports.get(src_ref as usize - 1)?;
        let mut src = objects::read_texture(pkg, se).ok()?;
        src.palette_ref = wet.palette_ref;
        let palette = self.palette_of(pkg_name, src.palette_ref);
        let mut mips = Vec::new();
        for level in 0..src.mips.len() {
            match src.mip_to_rgba8(level, palette.as_ref()) {
                Some(m) => mips.push(m),
                None => break,
            }
        }
        if mips.is_empty() {
            return None;
        }
        Some(TextureImage { name: path.to_string(), width: src.width(), height: src.height(), mips, bc1: false, bc3: false })
    }

    /// A ScriptedTexture (drawn into at run time by its NotifyActor - The Nameless Mod's TV screens): its
    /// SourceTexture as the picture under the text, else a black USize x VSize sheet.
    pub fn load_scripted(&mut self, path: &str) -> Option<TextureImage> {
        let (pkg_name, rest) = path.split_once('.')?;
        let (src_path, w, h) = {
            let pkg = self.package(pkg_name)?;
            let e = pkg.find_export_of_class(rest, "ScriptedTexture")?;
            if pkg.class_name(e.class_index) != "ScriptedTexture" {
                return None;
            }
            let t = objects::read_texture(pkg, e).ok();
            let props = t.as_ref().map(|t| t.props.clone()).unwrap_or_default();
            let num = |k: &str, d: u32| match unreal_pkg::props::find(&props, k) {
                Some(unreal_pkg::props::Value::Int(v)) if *v > 0 => *v as u32,
                _ => d,
            };
            let src = match unreal_pkg::props::find(&props, "SourceTexture") {
                Some(unreal_pkg::props::Value::Object(i)) if *i != 0 => Some(pkg.object_path(*i)),
                _ => None,
            };
            (src, num("USize", 256), num("VSize", 256))
        };
        if let Some(sp) = src_path {
            if let Some((t, mut mips)) = self.load_ext(&sp, false) {
                // One level: the picture is redrawn with its text at run time.
                mips.truncate(1);
                return Some(TextureImage { name: path.to_string(), width: t.width(), height: t.height(), mips, bc1: false, bc3: false });
            }
        }
        let (w, h) = (w.clamp(1, 2048), h.clamp(1, 2048));
        let mut px = vec![0u8; (w * h * 4) as usize];
        px.chunks_mut(4).for_each(|c| c[3] = 255);
        Some(TextureImage { name: path.to_string(), width: w, height: h, mips: vec![px], bc1: false, bc3: false })
    }

    /// Like `load_image` but palette index 0 is always transparent (UI icons are drawn masked).
    pub fn load_image_masked(&mut self, path: &str) -> Option<TextureImage> {
        let (t, mips) = self.load_ext(path, true)?;
        Some(TextureImage { name: path.to_string(), width: t.width(), height: t.height(), mips, bc1: false, bc3: false })
    }

    fn package(&mut self, name: &str) -> Option<&Package> {
        let key = name.to_ascii_lowercase();
        if !self.pkgs.contains_key(&key) {
            let p = Package::open(self.dir.join(format!("{name}.utx")))
                .or_else(|_| Package::open(self.sys_dir.join(format!("{name}.u"))))
                .ok();
            self.pkgs.insert(key.clone(), p);
        }
        self.pkgs.get(&key).and_then(|p| p.as_ref())
    }

    pub fn load(&mut self, path: &str) -> Option<(Texture, Vec<Vec<u8>>)> {
        self.load_ext(path, false)
    }

    fn palette_of(&mut self, pkg_name: &str, palette_ref: i32) -> Option<Palette> {
        let pkg = self.package(pkg_name)?;
        if palette_ref > 0 {
            let pe = pkg.exports.get(palette_ref as usize - 1)?;
            objects::read_palette(pkg, pe).ok()
        } else if palette_ref < 0 {
            let full = pkg.object_path(palette_ref);
            let (ppkg, prest) = full.split_once('.')?;
            let (ppkg, prest) = (ppkg.to_string(), prest.to_string());
            let pk = self.package(&ppkg)?;
            let pe = pk.find_export_by_path(&prest)?;
            objects::read_palette(pk, pe).ok()
        } else {
            None
        }
    }

    /// A procedural FireTexture, ready to animate (None for ordinary textures).
    pub fn load_fire(&mut self, path: &str) -> Option<firetex::FireTex> {
        let (pkg_name, rest) = path.split_once('.')?;
        let pkg = self.package(pkg_name)?;
        let e = pkg.find_export_of_class(rest, "Texture")?;
        let class = pkg.class_name(e.class_index).to_string();
        if class == "WetTexture" || class == "WaveTexture" {
            return self.load_water(path);
        }
        if class != "FireTexture" {
            return None;
        }
        let tex = objects::read_texture(pkg, e).ok()?;
        let pal = self.palette_of(pkg_name, tex.palette_ref)?;
        let mut colors = [[0u8; 4]; 256];
        for (i, c) in pal.colors.iter().take(256).enumerate() {
            colors[i] = [c[0], c[1], c[2], 255];
        }
        let ip = |n: &str, d: i32| match unreal_pkg::props::find(&tex.props, n) {
            Some(unreal_pkg::props::Value::Int(v)) => *v,
            Some(unreal_pkg::props::Value::Byte(v)) => *v as i32,
            _ => d,
        };
        // FireTexture's class default is bRising = False (only non-default values are saved, so a missing
        // property means false).
        let rising = matches!(unreal_pkg::props::find(&tex.props, "bRising"), Some(unreal_pkg::props::Value::Bool(true)));
        let w = ip("UClamp", tex.width() as i32).max(1) as usize;
        let h = ip("VClamp", tex.height() as i32).max(1) as usize;
        let mut f = firetex::FireTex::new(w, h, &tex.sparks, colors, ip("RenderHeat", 255) as u8, rising, ip("SparksLimit", 1024) as usize);
        // Stand-ins where the spark simulation falls short (see firetex::Mode).
        let lower = rest.to_ascii_lowercase();
        if lower.ends_with("flame_b") {
            f.mode = firetex::Mode::Ball;
        } else if lower.ends_with("flmethrwr_flme") {
            f.mode = firetex::Mode::Pilot;
        }
        Some(f)
    }

    /// A WetTexture / WaveTexture as a running water simulation (watertex.rs), wrapped as a procedural FireTex.
    pub fn load_water(&mut self, path: &str) -> Option<firetex::FireTex> {
        let (pkg_name, rest) = path.split_once('.')?;
        let pkg = self.package(pkg_name)?;
        let e = pkg.find_export_of_class(rest, "Texture")?;
        let class = pkg.class_name(e.class_index).to_string();
        let tex = objects::read_texture(pkg, e).ok()?;
        let p = |n: &str| unreal_pkg::props::find(&tex.props, n).cloned();
        let ip = |n: &str, d: i32| match p(n) {
            Some(unreal_pkg::props::Value::Int(v)) => v,
            Some(unreal_pkg::props::Value::Byte(v)) => v as i32,
            _ => d,
        };
        let w = ip("USize", tex.width() as i32).max(1) as usize;
        let h = ip("VSize", tex.height() as i32).max(1) as usize;
        let drops: Vec<[u8; 8]> = tex
            .props
            .iter()
            .filter(|q| q.name == "Drops")
            .filter_map(|q| match &q.value {
                unreal_pkg::props::Value::Struct(_, b) if b.len() >= 8 => Some([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]),
                _ => None,
            })
            .take(ip("NumDrops", 256).clamp(0, 256) as usize)
            .collect();
        let wave_amp = ip("WaveAmp", 128).clamp(0, 255) as u8;
        let look = if class == "WetTexture" {
            // The source picture through the WetTexture's own palette (as load_wet draws it).
            let img = self.load_wet(path)?;
            let m0 = img.mips.into_iter().next()?;
            if m0.len() < w * h * 4 {
                return None;
            }
            watertex::Look::Wet { source: m0.chunks_exact(4).take(w * h).map(|c| [c[0], c[1], c[2], c[3]]).collect() }
        } else {
            let pal = self.palette_of(pkg_name, tex.palette_ref)?;
            let mut colors = [[0u8; 4]; 256];
            for (i, c) in pal.colors.iter().take(256).enumerate() {
                colors[i] = [c[0], c[1], c[2], 255];
            }
            watertex::Look::Wave {
                palette: colors,
                light: ip("BumpMapLight", 50) as f32,
                angle: ip("BumpMapAngle", 0) as f32 / 256.0 * std::f32::consts::TAU,
                phong_range: ip("PhongRange", 0) as f32,
                phong_size: ip("PhongSize", 0) as f32,
            }
        };
        Some(firetex::FireTex::from_water(watertex::WaterSim::new(w, h, &drops, wave_amp, look)))
    }

    /// A texture's animation (Texture.AnimNext chain): every frame's path from this one round the loop, and the
    /// frame rates (MinFrameRate, MaxFrameRate). None when the texture doesn't animate.
    pub fn anim_chain(&mut self, path: &str) -> Option<(Vec<String>, f32, f32)> {
        let mut frames = vec![path.to_string()];
        let mut rates = (0.0, 0.0);
        let mut cur = path.to_string();
        for i in 0..64 {
            let (pkg_name, rest) = cur.split_once('.')?;
            let (pkg_name, rest) = (pkg_name.to_string(), rest.to_string());
            let pkg = self.package(&pkg_name)?;
            let rest = rest.as_str();
            let e = pkg.find_export_of_class(rest, "Texture")?;
            let (_r, ps) = objects::open_object(pkg, e).ok()?;
            let fl = |n: &str| match props::find(&ps, n) {
                Some(Value::Float(v)) => *v,
                _ => 0.0,
            };
            if i == 0 {
                rates = (fl("MinFrameRate"), fl("MaxFrameRate"));
            }
            let next = match props::find(&ps, "AnimNext") {
                Some(Value::Object(o)) if *o != 0 => *o,
                _ => break,
            };
            let np = pkg.object_path(next);
            // Imports name their own package; exports are relative to this one.
            let full = if next > 0 { format!("{pkg_name}.{np}") } else { np };
            if full.eq_ignore_ascii_case(path) || frames.iter().any(|f| f.eq_ignore_ascii_case(&full)) {
                break;
            }
            frames.push(full.clone());
            cur = full;
        }
        (frames.len() > 1).then_some((frames, rates.0, rates.1))
    }

    fn hd_package(&mut self, name: &str) -> Option<&Package> {
        let key = name.to_ascii_lowercase();
        if !self.hd_pkgs.contains_key(&key) {
            let p = unreal_pkg::paths::hd_texture_dirs()
                .iter()
                .find_map(|d| unreal_pkg::paths::find_ci(d, &format!("{name}.utx")))
                .and_then(|f| Package::open(f).ok());
            self.hd_pkgs.insert(key.clone(), p);
        }
        self.hd_pkgs.get(&key).and_then(|p| p.as_ref())
    }

    /// The HD texture mod's version of a texture, when it has one stored compressed (New Vision keeps the game's
    /// palettized mips and adds a DXT1 set at up to 1024 x 1024; its USize / VSize stay the game's).
    fn load_hd_tex(&mut self, path: &str, force_mask: bool) -> Option<(Texture, Vec<Vec<u8>>)> {
        if !self.hd_scope || !unreal_pkg::paths::has_hd_textures() {
            return None;
        }
        let (pkg_name, rest) = path.split_once('.')?;
        let pkg = self.hd_package(pkg_name)?;
        let e = pkg.find_export_of_class(rest, "Texture")?;
        if pkg.class_name(e.class_index) != "Texture" {
            return None;
        }
        let mut tex = objects::read_texture(pkg, e).ok()?;
        if tex.format == unreal_pkg::objects::tex_format::P8 {
            return None;
        }
        // The game's texture decides whether it's see-through: New Vision's replacements don't always carry bMasked
        // (Battery Park's ChainLinks vent grates drew their holes black).
        if force_mask || self.orig_masked(path) {
            tex.masked = true;
        }
        let mut mips = Vec::new();
        for level in 0..tex.mips.len() {
            match tex.mip_to_rgba8(level, None) {
                Some(m) => mips.push(m),
                None => break,
            }
        }
        if mips.is_empty() {
            return None;
        }
        // A masked game texture whose HD replacement was stored without punch-through alpha: the holes come from
        // the game's own picture (its palette index 0), stretched to each mip.
        if tex.masked && mips.first().is_some_and(|m| m.chunks_exact(4).all(|px| px[3] >= 128)) {
            if let Some((ow, oh, alpha)) = self.orig_alpha(path) {
                for (level, m) in mips.iter_mut().enumerate() {
                    let (w, h) = ((tex.width() >> level).max(1) as usize, (tex.height() >> level).max(1) as usize);
                    if m.len() != w * h * 4 {
                        continue;
                    }
                    for y in 0..h {
                        let oy = (y * oh / h).min(oh - 1);
                        for x in 0..w {
                            let ox = (x * ow / w).min(ow - 1);
                            m[(y * w + x) * 4 + 3] = alpha[oy * ow + ox];
                        }
                    }
                }
            }
        }
        // Masked textures: DXT1's punch-through alpha already marks the see-through texels; opaque ones keep
        // alpha 255 everywhere.
        if !tex.masked {
            for m in &mut mips {
                for px in m.chunks_exact_mut(4) {
                    px[3] = 255;
                }
            }
        }
        Some((tex, mips))
    }

    /// The game's own texture's see-through texels (mip 0: width, height, alpha per texel).
    fn orig_alpha(&mut self, path: &str) -> Option<(usize, usize, Vec<u8>)> {
        let (pkg_name, rest) = path.split_once('.')?;
        let tex = self.read_raw(path, false)?;
        let _ = rest;
        let palette = self.palette_of(pkg_name, tex.palette_ref);
        let rgba = tex.mip_to_rgba8(0, palette.as_ref())?;
        let (w, h) = (tex.mips.first()?.width as usize, tex.mips.first()?.height as usize);
        Some((w, h, rgba.chunks_exact(4).map(|p| p[3]).collect()))
    }

    /// The game's own texture is masked (bMasked), whatever the HD / DDS replacement says.
    fn orig_masked(&mut self, path: &str) -> bool {
        self.read_raw(path, false).is_some_and(|t| t.masked)
    }

    /// A texture's size as the game lays it out (USize / VSize): UVs on level surfaces are in these texels even
    /// when an HD texture with more pixels is drawn.
    pub fn logical_size(t: &Texture) -> (u32, u32) {
        let ip = |n: &str, d: u32| match unreal_pkg::props::find(&t.props, n) {
            Some(unreal_pkg::props::Value::Int(v)) if *v > 0 => *v as u32,
            _ => d,
        };
        (ip("USize", t.width()), ip("VSize", t.height()))
    }

    /// A texture for the GPU: DXT1 ones (the HD mod's version first) stay compressed when the device takes BC1
    /// and nothing has to see through blocks the game draws opaque; the rest decode to RGBA8 as `load_ext`.
    /// The texture's DetailTexture (drawn over it up close by the original's renderers), as a full path.
    pub fn detail_of(&mut self, t: &Texture, path: &str) -> Option<String> {
        let (pkg_name, _) = path.split_once('.')?;
        match unreal_pkg::props::find(&t.props, "DetailTexture")? {
            unreal_pkg::props::Value::Object(i) if *i != 0 => {
                let pkg = self.package(pkg_name)?;
                // An export's path leaves out its own package; an import's starts with it.
                Some(if *i > 0 { format!("{pkg_name}.{}", pkg.object_path(*i)) } else { pkg.object_path(*i) })
            }
            unreal_pkg::props::Value::Path(p) => Some(p.clone()),
            _ => None,
        }
    }

    pub fn load_gpu(&mut self, path: &str, force_mask: bool) -> Option<(Texture, TextureImage)> {
        if let Some(r) = self.load_dds(path, force_mask, true) {
            return Some(r);
        }
        if bc1_supported() {
            let hd = if self.hd_scope && unreal_pkg::paths::has_hd_textures() { self.read_raw(path, true) } else { None };
            let from_hd = hd.is_some();
            if let Some(mut tex) = hd.or_else(|| self.read_raw(path, false)) {
                if from_hd && !tex.masked && self.orig_masked(path) {
                    tex.masked = true;
                }
                if let Some(mips) = bc1_mips(&tex).filter(|_| tex.width() % 4 == 0 && tex.height() % 4 == 0) {
                    // (A masked game texture whose HD version has no holes takes them from the game's picture:
                    // decoded below, not kept as BC1.)
                    let holes = bc1_has_holes(&mips[0]);
                    if (tex.masked || force_mask || !holes) && !(from_hd && tex.masked && !holes) {
                        if from_hd {
                            self.hd_used += 1;
                        }
                        let img = TextureImage { name: path.to_string(), width: tex.width(), height: tex.height(), mips, bc1: true, bc3: false };
                        return Some((tex, img));
                    }
                }
            }
        }
        let (mut t, mips) = self.load_ext(path, force_mask)?;
        if force_mask {
            // The texture's own bMasked (force_mask only decides how it decodes).
            t.masked = unreal_pkg::props::find(&t.props, "bMasked").is_some_and(|v| matches!(v, unreal_pkg::props::Value::Bool(true)));
        }
        let img = TextureImage { name: path.to_string(), width: t.width(), height: t.height(), mips, bc1: false, bc3: false };
        Some((t, img))
    }

    /// The texture object as stored (the HD mod's package with `hd`).
    fn read_raw(&mut self, path: &str, hd: bool) -> Option<Texture> {
        let (pkg_name, rest) = path.split_once('.')?;
        let pkg = if hd { self.hd_package(pkg_name)? } else { self.package(pkg_name)? };
        let e = pkg.find_export_of_class(rest, "Texture")?;
        if pkg.class_name(e.class_index) != "Texture" {
            return None;
        }
        objects::read_texture(pkg, e).ok()
    }

    /// A DDS override pack's version of a texture (unreal_pkg::paths::dds_for), with the game texture's properties
    /// (its USize / VSize still lay out the UVs) and mips sized like the picture. `gpu`: DXT1 / DXT5 stay
    /// compressed when the device takes them; everything else decodes to RGBA8.
    pub fn load_dds(&mut self, path: &str, force_mask: bool, gpu: bool) -> Option<(Texture, TextureImage)> {
        if !self.hd_scope {
            return None;
        }
        let file = unreal_pkg::paths::dds_for(path)?;
        let mut tex = self.read_raw(path, false)?;
        let bytes = std::fs::read(&file).ok()?;
        let d = dds::parse(&bytes)?;
        if force_mask {
            tex.masked = true;
        }
        // (Compressed pictures go to the GPU as they are only with sides that are multiples of 4.)
        let blocks = gpu && bc1_supported() && d.width % 4 == 0 && d.height % 4 == 0;
        let (bc1, bc3, mips) = match d.format {
            dds::Format::Bc1 if blocks => (true, false, d.mips.clone()),
            dds::Format::Bc3 if blocks => (false, true, d.mips.clone()),
            _ => {
                let mut m = dds::decode_all(&d);
                // Masked textures see through where alpha is low; opaque ones ignore alpha.
                if !tex.masked {
                    for lvl in &mut m {
                        for px in lvl.chunks_exact_mut(4) {
                            px[3] = 255;
                        }
                    }
                }
                (false, false, m)
            }
        };
        if mips.is_empty() {
            return None;
        }
        // The picture's sizes (callers take width / height from the texture); data stays with the image.
        let (mut w, mut h) = (d.width.max(1), d.height.max(1));
        tex.mips = mips
            .iter()
            .map(|_| {
                let m = unreal_pkg::objects::Mip { width: w, height: h, data: Vec::new() };
                w = (w / 2).max(1);
                h = (h / 2).max(1);
                m
            })
            .collect();
        self.dds_used += 1;
        let img = TextureImage { name: path.to_string(), width: d.width, height: d.height, mips, bc1, bc3 };
        Some((tex, img))
    }

    fn load_ext(&mut self, path: &str, force_mask: bool) -> Option<(Texture, Vec<Vec<u8>>)> {
        if let Some((t, img)) = self.load_dds(path, force_mask, false) {
            return Some((t, img.mips));
        }
        if let Some(hd) = self.load_hd_tex(path, force_mask) {
            self.hd_used += 1;
            return Some(hd);
        }
        let (pkg_name, rest) = path.split_once('.')?;
        let pkg = self.package(pkg_name)?;
        let e = pkg.find_export_of_class(rest, "Texture")?;
        if !pkg.class_name(e.class_index).contains("Texture") {
            return None;
        }
        let mut tex = objects::read_texture(pkg, e).ok()?;
        if force_mask {
            tex.masked = true;
        }
        let palette = self.palette_of(pkg_name, tex.palette_ref);
        let mut mips = Vec::new();
        for level in 0..tex.mips.len() {
            match tex.mip_to_rgba8(level, palette.as_ref()) {
                Some(m) => mips.push(m),
                None => break,
            }
        }
        if mips.is_empty() {
            return None;
        }
        Some((tex, mips))
    }
}

/// Find the game's `Textures` folder given the game root (the folder that contains `Maps`).
pub fn textures_dir(game_root: &Path) -> PathBuf {
    game_root.join("Textures")
}

/// A climbable face: its plane (unit normal, distance) and outline points.
#[derive(Clone, Debug)]
pub struct LadderFace {
    pub normal: [f64; 3],
    pub dist: f64,
    pub points: Vec<[f64; 3]>,
}

impl LadderFace {
    /// Is a cylinder (centre, radius, half-height) touching this face (within `slack` of its plane, inside its
    /// outline when projected onto it)?
    pub fn touches(&self, c: [f64; 3], radius: f64, half_height: f64, slack: f64) -> bool {
        let n = self.normal;
        let d = c[0] * n[0] + c[1] * n[1] + c[2] * n[2] - self.dist;
        if d.abs() > radius + slack {
            return false;
        }
        // Project the centre onto the plane and test against the polygon edges (convex), allowing the
        // cylinder's size as margin.
        let p = [c[0] - n[0] * d, c[1] - n[1] * d, c[2] - n[2] * d];
        let k = self.points.len();
        for i in 0..k {
            let a = self.points[i];
            let b = self.points[(i + 1) % k];
            let e = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
            // Inward edge normal = n x e (or e x n depending on winding): use the polygon centre to orient.
            let mut en = [n[1] * e[2] - n[2] * e[1], n[2] * e[0] - n[0] * e[2], n[0] * e[1] - n[1] * e[0]];
            let cen = self.points.iter().fold([0.0; 3], |acc, q| [acc[0] + q[0] / k as f64, acc[1] + q[1] / k as f64, acc[2] + q[2] / k as f64]);
            let to_c = [cen[0] - a[0], cen[1] - a[1], cen[2] - a[2]];
            if en[0] * to_c[0] + en[1] * to_c[1] + en[2] * to_c[2] < 0.0 {
                en = [-en[0], -en[1], -en[2]];
            }
            let l = (en[0] * en[0] + en[1] * en[1] + en[2] * en[2]).sqrt().max(1e-9);
            let dist = ((p[0] - a[0]) * en[0] + (p[1] - a[1]) * en[1] + (p[2] - a[2]) * en[2]) / l;
            let margin = if en[2].abs() / l > 0.7 { half_height } else { radius };
            if dist < -margin {
                return false;
            }
        }
        true
    }
}

/// A floor polygon: plane, outline (Unreal units) and index into `Level::floor_groups`.
#[derive(Clone, Debug)]
pub struct FloorFace {
    pub normal: [f64; 3],
    pub dist: f64,
    pub points: Vec<[f64; 3]>,
    pub group: u16,
    pub min: [f64; 2],
    pub max: [f64; 2],
}

/// A wall or ceiling polygon's plane, bounds and texture group.
#[derive(Clone, Debug)]
pub struct WallFace {
    pub normal: [f64; 3],
    pub dist: f64,
    pub group: u16,
    pub min: [f64; 3],
    pub max: [f64; 3],
}

impl Level {
    /// DeusExWeapon.GetWallMaterial: the texture group of the surface hit at `pos` with normal `normal`.
    pub fn wall_group(&self, pos: [f64; 3], normal: [f64; 3]) -> Option<&str> {
        if normal[2] > 0.5 {
            return self.floor_group([pos[0], pos[1], pos[2] + 1.0], 4.0);
        }
        let mut best: Option<(f64, u16)> = None;
        for w in &self.walls {
            let n = w.normal;
            if n[0] * normal[0] + n[1] * normal[1] + n[2] * normal[2] < 0.9 {
                continue;
            }
            if (0..3).any(|a| pos[a] < w.min[a] - 2.0 || pos[a] > w.max[a] + 2.0) {
                continue;
            }
            let off = (n[0] * pos[0] + n[1] * pos[1] + n[2] * pos[2] - w.dist).abs();
            if off < 3.0 && best.is_none_or(|(b, _)| off < b) {
                best = Some((off, w.group));
            }
        }
        best.and_then(|(_, g)| self.floor_groups.get(g as usize)).map(|s| s.as_str())
    }

    /// The map's DeusExLevelInfo actor (mission number, location, map name, true north, song).
    pub fn level_info(&self) -> Option<&actors::ActorInfo> {
        self.actors.iter().find(|a| a.class == "DeusExLevelInfo")
    }

    /// DeusExLevelInfo.missionNumber (0 when the map has none).
    pub fn mission_number(&self) -> i32 {
        match self.level_info().and_then(|a| unreal_pkg::props::find(&a.props, "missionNumber")) {
            Some(unreal_pkg::props::Value::Int(n)) => *n,
            Some(unreal_pkg::props::Value::Byte(n)) => *n as i32,
            _ => 0,
        }
    }

    /// DeusExPlayer.GetFloorMaterial: the texture group of the floor under `pos`, searching `down` units below.
    // native: Actor.TraceTexture
    pub fn floor_group(&self, pos: [f64; 3], down: f64) -> Option<&str> {
        let mut best: Option<(f64, u16)> = None;
        for f in &self.floors {
            if pos[0] < f.min[0] || pos[0] > f.max[0] || pos[1] < f.min[1] || pos[1] > f.max[1] {
                continue;
            }
            let n = f.normal;
            // Height of the plane at (x, y).
            let z = (f.dist - n[0] * pos[0] - n[1] * pos[1]) / n[2];
            let below = pos[2] - z;
            if below < -2.0 || below > down {
                continue;
            }
            if !point_in_xy(&f.points, pos[0], pos[1]) {
                continue;
            }
            if best.is_none_or(|(b, _)| below < b) {
                best = Some((below, f.group));
            }
        }
        best.and_then(|(_, g)| self.floor_groups.get(g as usize)).map(|s| s.as_str())
    }
}

fn point_in_xy(pts: &[[f64; 3]], x: f64, y: f64) -> bool {
    let mut inside = false;
    let k = pts.len();
    let mut j = k - 1;
    for i in 0..k {
        let (a, b) = (pts[i], pts[j]);
        if (a[1] > y) != (b[1] > y) && x < (b[0] - a[0]) * (y - a[1]) / (b[1] - a[1]) + a[0] {
            inside = !inside;
        }
        j = i;
    }
    inside
}

#[derive(Clone, Debug)]
pub struct Corona {
    pub pos: [f32; 3],
    pub texture: String,
    /// hsb(LightHue, LightSaturation, full brightness).
    pub color: [f32; 3],
    pub draw_scale: f32,
}

fn find_coronas(pkg: &Package, classes: &mut unreal_pkg::classes::ClassDb) -> Vec<Corona> {
    let mut out = Vec::new();
    for e in &pkg.exports {
        let c = pkg.class_name(e.class_index);
        if !c.to_ascii_lowercase().contains("light") {
            continue;
        }
        let Some(ps) = classes.actor_properties(pkg, e) else { continue };
        if !matches!(props::find(&ps, "bCorona"), Some(Value::Bool(true))) {
            continue;
        }
        let Some(Value::Vector(pos)) = props::find(&ps, "Location") else { continue };
        let texture = match props::find(&ps, "Skin") {
            Some(Value::Path(p)) => p.clone(),
            Some(Value::Object(i)) if *i != 0 => pkg.object_path(*i),
            _ => continue,
        };
        let byte = |n: &str, d: u8| match props::find(&ps, n) {
            Some(Value::Byte(b)) => *b,
            _ => d,
        };
        let color = lighting::hsv_white(byte("LightHue", 0), byte("LightSaturation", 255));
        let draw_scale = match props::find(&ps, "DrawScale") {
            Some(Value::Float(f)) => *f,
            _ => 1.0,
        };
        out.push(Corona { pos: *pos, texture, color, draw_scale });
    }
    out
}

/// Load a level by map file name (for example `01_NYC_UNATCOIsland.dx`) from a game root.
pub fn load_level(game_root: &Path, map_file: &str) -> Result<Level, String> {
    // Map names in exits and scripts don't always match the file's case (05_NYC_UNATCOMJ12Lab vs ...lab.dx); on a
    // case-sensitive file system look the file up (a mod overlay's copy first).
    let map_path = unreal_pkg::paths::find_ci(&game_root.join("Maps"), map_file).unwrap_or_else(|| game_root.join("Maps").join(map_file));
    let pkg = Package::open(&map_path).map_err(|e| format!("cannot open {}: {e}", map_path.display()))?;
    let mut classes = unreal_pkg::classes::ClassDb::open(&game_root.join("System"));
    build_level(&pkg, map_file, &textures_dir(game_root), &mut classes)
}

pub fn build_level(
    pkg: &Package,
    name: &str,
    tex_dir: &Path,
    classes: &mut unreal_pkg::classes::ClassDb,
) -> Result<Level, String> {
    let model = level_model(pkg)?;
    let zones = zones::Zones::read(pkg, &model, classes);
    let mut baked = lighting::bake(pkg, &model, classes, &zones.ambient);
    // Actors lit while this level is built start from their zone's ambient light too.
    let bsp_collision = collision::BspCollision::new(&model);
    actors::set_building_ambient(Some((bsp_collision.zone_tree(), zones.ambient.clone())));
    let sys_dir = tex_dir.parent().map(|p| p.join("System")).unwrap_or_default();
    let mut lib = TexLib { dir: tex_dir.to_path_buf(), sys_dir, pkgs: HashMap::new(), hd_pkgs: HashMap::new(), hd_scope: false, hd_used: 0, dds_used: 0, info: HashMap::new() };
    lib.hd_scope = true;
    let mut faces = faces::Faces::new(&model);
    {
        let cx = faces::FaceCx { pkg, model: &model, zones: &zones, tjunctions: tjunc::TJunctions::new(&model), emit_on: emissive::on() };
        for node in &model.nodes {
            faces.add(&cx, &mut lib, &baked, node);
        }
    }
    let texture_detail = faces.load_details(&mut lib);
    let faces::Faces { mut stats, mut textures, mut tex_cache, mut logical, mut batches, bmin, bmax, zone_sky, sky_area, ladders, floors, walls, floor_groups, lit_surfs, glow_faces, lit_windows, .. } = faces;
    let mut lights = lighting::collect_lights(pkg, &model, classes);
    // Emissive Surfaces: the glowing faces' light into the lightmap, and their lights for meshes.
    if !glow_faces.is_empty() {
        let t0 = std::time::Instant::now();
        let (em, mesh_lights) = emissive::emitters(&glow_faces, &lights);
        let texels = emissive::add_to_bake(&mut baked, &em, &bsp_collision);
        println!(
            "level: {} glowing surfaces ({} faces, {} emitters) lit {} lightmap texels in {} ms",
            mesh_lights.len(),
            glow_faces.len(),
            em.len(),
            texels,
            t0.elapsed().as_millis()
        );
        if std::env::var_os("DXL_EMITLOG").is_some() {
            let mut seen = std::collections::HashSet::new();
            for f in &glow_faces {
                if seen.insert(f.surf) {
                    let s = &model.surfaces[f.surf];
                    eprintln!("EMIT surf {} {} flags {:#x} colour {:.2?} at {:.0?} normal {:.2?}", f.surf, pkg.object_path(s.material), s.poly_flags, f.color, f.points[0], f.normal);
                }
            }
        }
        lights.extend(mesh_lights);
    }
    // Floodlit Statue: the lamps on its pedestal.
    if floods::on() {
        let em = floods::lamps(name, &bsp_collision);
        if !em.is_empty() {
            let texels = emissive::add_to_bake(&mut baked, &em, &bsp_collision);
            println!("level: {} floodlights on the pedestal lit {texels} lightmap texels", em.len());
        }
    }
    // Lit Windows: each throws its light on what's round it.
    if windows::on() {
        let t0 = std::time::Instant::now();
        let (em, mesh_lights) = lit_windows.lights(|p, d| {
            let p = glam::DVec3::new(p[0] as f64, p[1] as f64, p[2] as f64);
            emissive::hits(&bsp_collision, p, p - glam::DVec3::Z * d as f64)
        });
        emissive::add_to_bake(&mut baked, &em, &bsp_collision);
        println!("level: {} lit windows ({} near the ground) in {} ms", em.len(), mesh_lights.len(), t0.elapsed().as_millis());
        lights.extend(mesh_lights);
    }
    // Fine Shadows: the strongest lamps' shadows traced again, finer; and what lies open to the sky.
    let fine = {
        let only: Vec<usize> = baked.patches.iter().enumerate().filter(|(_, p)| lit_surfs.contains(&p.surf)).map(|(i, _)| i).collect();
        fine::build(&mut baked, &only, &batches, name)
    };
    let nav = nav::NavGraph::build(pkg, classes);
    let bounce_probes = bounce_light(name, &model, &mut baked, &lit_surfs, &tex_cache, &textures, &bsp_collision, &nav);
    // Street Detail: pipes, gutters, cornices and kerbs on the finished walls (they take the walls' light).
    let mut cables = Vec::new();
    if street::on() {
        let t0 = std::time::Instant::now();
        let built = street::build(&street::Site {
            map: name,
            batches: &batches,
            textures: &textures,
            patches: &baked.patches,
            atlas: baked.atlas(),
            collision: &bsp_collision,
            zone_sky: &zone_sky,
        });
        if !built.batches.is_empty() {
            let tris: usize = built.batches.iter().map(|b| b.indices.len() / 3).sum();
            println!("level: street detail: {} pipes, {:.0} m of gutters and cornices, {:.0} m of kerb, {} cables ({tris} triangles) in {} ms", built.counts.0, built.counts.1, built.counts.2, built.cables.len(), t0.elapsed().as_millis());
            textures.extend(built.textures);
            batches.extend(built.batches);
            cables = built.cables;
        }
    }
    let (mesh_actors, actor_list) = actors::build(pkg, classes, &mut lib, &mut textures);
    let movers = {
        let mut resolve = |material: i32, masked_face: bool| -> Option<(usize, bool, f32, f32)> {
            // A face drawn PF_Masked needs the picture's see-through texels even when the texture isn't flagged
            // bMasked (chain-link vent grates drew solid): load it again masked, in place.
            if masked_face {
                if let Some(Some((i, false))) = tex_cache.get(&material).copied() {
                    let path = pkg.object_path(material);
                    if let Some((_, mips)) = lib.load_gpu(&path, true) {
                        let old = &textures[i];
                        if mips.width == old.width && mips.height == old.height {
                            textures[i] = TextureImage { name: path.clone(), width: mips.width, height: mips.height, mips: mips.mips, bc1: mips.bc1, bc3: mips.bc3 };
                            tex_cache.insert(material, Some((i, true)));
                        }
                    }
                }
            }
            let entry = tex_cache.entry(material).or_insert_with(|| {
                let path = pkg.object_path(material);
                let (t, mips) = lib.load_gpu(&path, masked_face)?;
                let idx = textures.len();
                let (lw, lh) = TexLib::logical_size(&t);
                logical.insert(idx, (lw as f32, lh as f32));
                textures.push(TextureImage { name: path.clone(), width: t.width(), height: t.height(), mips: mips.mips, bc1: mips.bc1, bc3: mips.bc3 });
                Some((idx, t.masked))
            });
            let (i, m) = (*entry)?;
            let (w, h) = logical.get(&i).copied().unwrap_or((textures[i].width as f32, textures[i].height as f32));
            Some((i, m, w, h))
        };
        movers::build(pkg, &actor_list, &mut resolve)
    };
    stats.textures = textures.len();

    let player_start = find_player_start(pkg);
    stats.actors = pkg.exports.len();

    if batches.is_empty() {
        return Err("level produced no geometry".to_string());
    }
    let coronas = find_coronas(pkg, classes);
    let (ambient_sounds, song) = actors::sound_actors(pkg, classes);
    let nano_keys = distributed_keys(pkg, &actor_list);
    if lib.hd_used > 0 {
        println!("level: {} HD textures", lib.hd_used);
    }
    actors::set_building_ambient(None);
    bounce::set_building(None);
    Ok(Level {
        texture_detail,
        zone_ambient: zones.ambient,
        zone_echo: zones.echo,
        nano_keys,
        name: name.to_string(),
        coronas,
        ladders,
        floors,
        walls,
        floor_groups,
        ambient_sounds,
        song,
        textures,
        batches,
        cables,
        player_start,
        lightmap: Some({
            let mut atlas = baked.into_atlas();
            atlas.fine = fine;
            atlas.patches.retain(|p| lit_surfs.contains(&p.surf));
            atlas
        }),
        collision: bsp_collision,
        blockers: actors::blockers(&actor_list),
        players_only: actors::players_only(&actor_list),
        monster_blocks: actors::monster_blocks(&actor_list),
        mesh_actors,
        movers,
        nav,
        bounce_probes,
        zone_water: zones.water,
        zone_pain: zones.pain,
        zone_rules: zones.rules,
        zone_sky,
        sky_area,
        lights,
        actors: actor_list,
        sky_origin: zones.sky_loc.map(ue_to_bevy),
        sky_rooms: zones.sky_rooms.iter().map(|r| ue_to_bevy(r.1)).collect(),
        zone_sky_room: zones.sky_room,
        bounds_min: bmin,
        bounds_max: bmax,
        stats,
        names: pkg.names.clone(),
    })
}

/// The level's own BSP is the Model with the most nodes.
fn level_model(pkg: &Package) -> Result<objects::Model, String> {
    let mut best: Option<objects::Model> = None;
    for e in &pkg.exports {
        if pkg.class_name(e.class_index) != "Model" {
            continue;
        }
        if let Ok(m) = objects::read_model(pkg, e) {
            if best.as_ref().map(|b| m.nodes.len() > b.nodes.len()).unwrap_or(true) {
                best = Some(m);
            }
        }
    }
    best.ok_or_else(|| "map contains no BSP model".to_string())
}

/// Bounce Light: one bounce of the baked light (and its colour) into the lightmap, and probes for actors.
#[allow(clippy::too_many_arguments)]
fn bounce_light(
    name: &str,
    model: &objects::Model,
    baked: &mut lighting::Baked,
    lit_surfs: &std::collections::HashSet<usize>,
    tex_cache: &HashMap<i32, Option<(usize, bool)>>,
    textures: &[TextureImage],
    bsp_collision: &collision::BspCollision,
    nav: &nav::NavGraph,
) -> Option<std::sync::Arc<bounce::Probes>> {
    let only: Vec<usize> = baked.patches.iter().enumerate().filter(|(_, p)| lit_surfs.contains(&p.surf)).map(|(i, _)| i).collect();
    if bounce::strength() > 0.0 && !only.is_empty() {
        let mut albedo_by_tex: HashMap<usize, [f32; 3]> = HashMap::new();
        let albedo: Vec<[f32; 3]> = baked
            .patches
            .iter()
            .map(|p| {
                let Some(s) = model.surfaces.get(p.surf) else { return [0.3; 3] };
                match tex_cache.get(&s.material).copied().flatten() {
                    Some((ti, _)) => *albedo_by_tex.entry(ti).or_insert_with(|| textures.get(ti).and_then(bounce::average_albedo).unwrap_or([0.3; 3])),
                    None => [0.3; 3],
                }
            })
            .collect();
        let extra: Vec<[f32; 3]> = nav.points.iter().map(|n| [n.pos[0] as f32, n.pos[1] as f32, n.pos[2] as f32]).collect();
        let (_, probes) = bounce::add_to_bake(baked, &only, &albedo, bsp_collision, &extra, name);
        let probes = std::sync::Arc::new(probes);
        bounce::set_building(Some(probes.clone()));
        Some(probes)
    } else {
        bounce::set_building(None);
        None
    }
}

/// Spec (our words): with several player starts and no portal in the URL, the one used is the last PlayerStart
/// met along the level's navigation chain (LevelInfo.NavigationPointList, then each point's nextNavigationPoint),
/// not the first one stored in the file (traced: 15_Area51_Bunker starts at PlayerStart2). A level without the
/// chain uses the first stored one.
fn find_player_start(pkg: &Package) -> Option<PlayerStart> {
    let read = |i: usize| -> Option<Vec<props::Property>> {
        let e = &pkg.exports[i];
        let mut r = Reader::new(pkg.export_data(e), 0);
        if e.flags & props::RF_HAS_STACK != 0 && props::skip_state_frame(&mut r).is_err() {
            return None;
        }
        props::read_properties(pkg, &mut r).ok()
    };
    let start_from = |ps: &[props::Property]| -> Option<PlayerStart> {
        let Some(Value::Vector(loc)) = props::find(ps, "Location") else { return None };
        let yaw = match props::find(ps, "Rotation") {
            Some(Value::Rotator(rot)) => rot[1] as f32 / 65536.0 * std::f32::consts::TAU,
            _ => 0.0,
        };
        Some(PlayerStart { position: ue_to_bevy(*loc), yaw })
    };
    let mut player_start = None;
    if let Some(li) = pkg.exports.iter().position(|e| e.size > 0 && pkg.class_name(e.class_index) == "LevelInfo") {
        let mut cur = match read(li).as_deref().and_then(|ps| props::find(ps, "NavigationPointList")) {
            Some(Value::Object(o)) => *o,
            _ => 0,
        };
        let mut steps = 0;
        while cur > 0 && (cur as usize) <= pkg.exports.len() && steps < 200_000 {
            let i = cur as usize - 1;
            let Some(ps) = read(i) else { break };
            if pkg.exports[i].size > 0 && pkg.class_name(pkg.exports[i].class_index) == "PlayerStart" {
                if let Some(s) = start_from(&ps) {
                    player_start = Some(s);
                }
            }
            cur = match props::find(&ps, "nextNavigationPoint") {
                Some(Value::Object(o)) => *o,
                _ => 0,
            };
            steps += 1;
        }
    }
    if player_start.is_none() {
        for (i, e) in pkg.exports.iter().enumerate() {
            if e.size == 0 || pkg.class_name(e.class_index) != "PlayerStart" {
                continue;
            }
            if let Some(s) = read(i).as_deref().and_then(start_from) {
                player_start = Some(s);
                break;
            }
        }
    }
    player_start
}

/// The NanoKeys the map hands to its pawns (PickupDistributor): pawn tag, key code, description.
fn distributed_keys(pkg: &Package, actor_list: &[actors::ActorInfo]) -> Vec<(String, String, String)> {
    let mut nano_keys = Vec::new();
    for a in actor_list.iter().filter(|a| a.class == "PickupDistributor") {
        for p in &a.props {
            if p.name != "NanoKeyData" {
                continue;
            }
            if let Value::Struct(_, b) = &p.value {
                let mut r = Reader::new(b, 0);
                let name = |r: &mut Reader| -> Option<String> {
                    let i = r.compact_index().ok()?;
                    pkg.names.get(i as usize).cloned()
                };
                if let (Some(tag), Some(key), Ok(desc)) = (name(&mut r), name(&mut r), r.fstring()) {
                    if tag != "None" && !tag.is_empty() {
                        nano_keys.push((tag, key, desc));
                    }
                }
            }
        }
    }
    nano_keys
}

/// Tileable 256x256 water texture with a full mip chain (sum of periodic sines).
fn synth_water(name: &str) -> TextureImage {
    let n = 256usize;
    let tau = std::f32::consts::TAU;
    let mut base = vec![0u8; n * n * 4];
    for y in 0..n {
        for x in 0..n {
            let (fx, fy) = (x as f32 / n as f32, y as f32 / n as f32);
            let mut v = 0.0;
            for (i, &(kx, ky, ph)) in [(3.0, 2.0, 0.0), (5.0, -4.0, 1.3), (-7.0, 6.0, 2.1), (11.0, 9.0, 0.7), (2.0, -13.0, 4.0)].iter().enumerate() {
                v += ((fx * kx + fy * ky) * tau + ph).sin() / (1.0 + i as f32 * 0.6);
            }
            let t = (v * 0.18 + 0.5).clamp(0.0, 1.0);
            let o = (y * n + x) * 4;
            base[o] = (20.0 + 45.0 * t) as u8;
            base[o + 1] = (60.0 + 80.0 * t) as u8;
            base[o + 2] = (85.0 + 90.0 * t) as u8;
            base[o + 3] = 255;
        }
    }
    let mut mips = vec![base];
    let mut sz = n;
    while sz > 1 {
        let prev = mips.last().unwrap().clone();
        let ns = sz / 2;
        let mut m = vec![0u8; ns * ns * 4];
        for y in 0..ns {
            for x in 0..ns {
                for c in 0..4 {
                    let g = |xx: usize, yy: usize| prev[(yy * sz + xx) * 4 + c] as u32;
                    m[(y * ns + x) * 4 + c] = ((g(2 * x, 2 * y) + g(2 * x + 1, 2 * y) + g(2 * x, 2 * y + 1) + g(2 * x + 1, 2 * y + 1)) / 4) as u8;
                }
            }
        }
        mips.push(m);
        sz = ns;
    }
    TextureImage { name: name.to_string(), width: n as u32, height: n as u32, mips, bc1: false, bc3: false }
}

/// Location (Unreal units) of the first SkyZoneInfo actor.
fn find_sky_location(pkg: &Package) -> Option<[f32; 3]> {
    for e in &pkg.exports {
        if e.size == 0 || pkg.class_name(e.class_index) != "SkyZoneInfo" {
            continue;
        }
        let mut r = Reader::new(pkg.export_data(e), 0);
        if e.flags & props::RF_HAS_STACK != 0 && props::skip_state_frame(&mut r).is_err() {
            continue;
        }
        if let Ok(ps) = props::read_properties(pkg, &mut r) {
            if let Some(Value::Vector(loc)) = props::find(&ps, "Location") {
                return Some(*loc);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unit_conversion_swaps_axes() {
        let b = ue_to_bevy([52.5, 105.0, 157.5]);
        assert!((b[0] - 1.0).abs() < 1e-5 && (b[1] - 3.0).abs() < 1e-5 && (b[2] - 2.0).abs() < 1e-5);
    }
}
