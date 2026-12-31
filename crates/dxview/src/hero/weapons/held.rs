//! The weapon in hand: its clips, its state, down-the-sights placement.

use super::*;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum WState {
    Selecting,
    Idle,
    Firing,
    Reloading,
    Lowering,
}

/// A simple keyframe player over an `AnimMesh` sequence.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Clip {
    pub start: usize,
    pub frames: usize,
    pub rate: f32,
    pub looping: bool,
    pub t: f32,
}

impl Clip {
    // native: Actor.PlayAnim
    // native: Actor.LoopAnim
    // native: Actor.HasAnim
    pub fn named(mesh: &AnimMesh, name: &str, looping: bool) -> Option<Clip> {
        let s = mesh
            .seqs
            .iter()
            .find(|s| s.name.eq_ignore_ascii_case(name))?;
        Some(Clip {
            start: s.start_frame.max(0) as usize,
            frames: s.num_frames.max(1) as usize,
            rate: s.rate,
            looping,
            t: 0.0,
        })
    }
    pub fn frame(&self) -> f32 {
        let f = self.t * self.rate;
        if self.looping {
            f
        } else {
            f.min(self.frames as f32 - 1.0)
        }
    }
    // native: Actor.FinishAnim
    // native: Actor.IsAnimating
    pub fn done(&self) -> bool {
        !self.looping && self.t * self.rate >= self.frames as f32 - 1.0
    }
}

/// `Held::phase`: an overhaul's script runs the reload.
pub(super) const OWN_RELOAD: u8 = 9;

pub struct Held {
    /// The pose last written into the view model's meshes (clip start, frames, frame): an unchanged pose isn't
    /// re-uploaded (HDTP view models are dense).
    pub last_pose: Option<(usize, usize, u32)>,
    pub stats: WeaponStats,
    pub mesh: Arc<AnimMesh>,
    pub parts: Vec<MeshPart>,
    pub handles: Vec<Handle<Mesh>>,
    pub state: WState,
    pub clip: Clip,
    pub timer: f32,
    pub relight: f32,
    /// SkilledTool UseIt/StopIt: a lockpick or multitool is being worked (UseBegin, UseLoop, UseEnd).
    pub using: bool,
    /// Laser sight on (ToggleLaser, ']'): shots go dead on.
    pub lasing: bool,
    /// A grenade thrown or placed partway through the Attack/Place animation: (class, where, direction, wall normal).
    pub pending_throw: Option<(String, DVec3, DVec3, Option<DVec3>)>,
    /// That was the last one: the weapon goes once the animation ends.
    pub last_throw: bool,
    /// Lock-on (bCanTrack): mode (0 none, 1 invalid, 2 range, 3 acquire, 4 locked), timer, locked target, range.
    pub lock_mode: u8,
    pub lock_timer: f32,
    pub lock_target: Option<usize>,
    pub target_range: f64,
    /// SoundTimer for the lock-on beeps.
    pub beep_timer: f32,
    /// The sawed-off's Shoot animation notify (SawedOffCockSound at 40%) has fired for this shot.
    pub racked: bool,
    /// The last shot took the clip's last round (NormalFire's auto-reload starts at once).
    pub emptied: bool,
    /// The scope was up when a reload started: it goes back up once the reload is done.
    pub rescope: bool,
    /// FlameThrowerOn.flameShotCount: the fire sound and firing anim come every seventh shot of a held burst.
    pub flame_shots: u32,
    /// A melee swing whose hit hasn't landed yet: the Attack animations call HandToHandAttack halfway through.
    pub melee_pending: bool,
    /// Reload state script position: 0 ReloadBegin, 1 looping Reload, 2 ReloadEnd.
    pub phase: u8,
    pub flash: Option<Entity>,
    /// Visible Attachments / HDTP: what the view model was built showing (rebuilt when a mod is fitted, the laser
    /// toggled, the ammo changed or the clip ran dry); None for meshes neither mod has.
    pub vis: Option<String>,
    /// Modern Aiming's sights on an original (not HDTP) view model: the barrel's tip in the model's own space (Unreal
    /// view axes, units, scaled), from the muzzle-flash section or the mesh's front. Down the sights the model is
    /// moved so this lies just under the middle of the view. None for HDTP models, whose sights sit on the model's
    /// own centre line (the original placement, raised, lines them up).
    pub sight: Option<[f32; 3]>,
    /// Down the sights on an HDTP model (no `sight`): how far it is lowered so its body clears the view's middle.
    pub sight_drop: f32,
    /// The view model's vertex positions as last drawn, per part (camera space), and a tween from such a pose into
    /// the current sequence (positions, seconds so far).
    pub shown: Vec<Vec<[f32; 3]>>,
    pub tween: Option<(Vec<Vec<[f32; 3]>>, f32)>,
    /// That tween's length (VIEW_TWEEN; Smooth Animation: longer into a different sequence).
    pub tween_len: f32,
    /// Melee Bash: seconds into a butt-stroke / pistol-whip with this gun, and whether its blow has landed.
    pub bash: Option<f32>,
    pub bash_hit: bool,
}

/// Seconds a view model takes to ease into a new sequence.
pub(super) const VIEW_TWEEN: f32 = 0.1;

/// Smooth Animation: into a different sequence (not a shot restarting its own) it eases this long.
pub(super) const SMOOTH_VIEW_TWEEN: f32 = 0.18;

/// How far under the line of sight (units) an original view model's barrel sits down the sights.
pub(super) const SIGHT_DROP: f32 = 1.7;

/// Down the sights, solid parts near the centre line stay this far (tan of the angle) under the view's middle.
pub(super) const SIGHT_CLEAR: f32 = 0.06;

pub(super) const SIGHT_MAX_EXTRA: f32 = 6.0;

/// See `Held::sight`.
pub(super) fn sight_point(am: &AnimMesh, parts: &[MeshPart], muzzle_slot: Option<u32>, scale: f32, hdtp: bool, view_x: f32) -> Option<[f32; 3]> {
    if hdtp {
        return None;
    }
    // The resting pose: Still, else the idle, else the first sequence that isn't the whole mesh.
    let seq = ["Still", "Idle1", "Idle"]
        .iter()
        .find_map(|n| am.seqs.iter().find(|s| s.name.eq_ignore_ascii_case(n)))
        .or_else(|| am.seqs.iter().find(|s| !s.name.eq_ignore_ascii_case("All")))?;
    let (start, frames) = (seq.start_frame.max(0) as usize, seq.num_frames.max(1) as usize);
    let at = |v: u32| {
        let p = am.sample(start, frames, 0.0, v as usize);
        Vec3::new(p[0] * scale, p[1] * scale, p[2] * scale)
    };
    let flash = match muzzle_slot {
        Some(slot) => parts.iter().position(|p| p.slots.contains(&slot)),
        None => parts.iter().position(|p| p.class == SurfaceClass::Translucent && p.unlit),
    };
    let pts: Vec<Vec3> = match flash {
        Some(i) => parts[i].vert_ids.iter().map(|&v| at(v)).collect(),
        None => {
            // No muzzle flash (crossbow, plasma, flamethrower): the front 6% of the mesh.
            let all: Vec<Vec3> = parts.iter().filter(|p| p.class != SurfaceClass::Translucent).flat_map(|p| p.vert_ids.iter().map(|&v| at(v))).collect();
            let (lo, hi) = all.iter().fold((f32::MAX, f32::MIN), |a, p| (a.0.min(p.x), a.1.max(p.x)));
            all.into_iter().filter(|p| p.x >= hi - (hi - lo) * 0.06).collect()
        }
    };
    if pts.is_empty() {
        return None;
    }
    let mut c = pts.iter().fold(Vec3::ZERO, |a, p| a + *p) / pts.len() as f32;
    // Side to side: the middle of the barrel's own front end, not the flash's. A muzzle-flash sprite can sit off to
    // one side of the barrel (the stealth pistol's, about 6 units), and centring it pushed the gun over by as much.
    if flash.is_some() {
        let solid: Vec<Vec3> = parts.iter().filter(|p| p.class != SurfaceClass::Translucent).flat_map(|p| p.vert_ids.iter().map(|&v| at(v))).collect();
        let (lo, hi) = solid.iter().fold((f32::MAX, f32::MIN), |a, p| (a.0.min(p.x), a.1.max(p.x)));
        let (ylo, yhi) = solid.iter().filter(|p| p.x >= hi - (hi - lo) * 0.08).fold((f32::MAX, f32::MIN), |a, p| (a.0.min(p.y), a.1.max(p.y)));
        if ylo <= yhi {
            c.y = (ylo + yhi) * 0.5;
        }
    }
    // Clearance: with the tip just under the middle of the view, a gun whose body rises behind the tip (a carry
    // handle, a high receiver: the assault rifle) fills the middle of the screen. Lower it until no solid part near
    // the centre line comes within SIGHT_CLEAR of the view's middle (at most SIGHT_MAX_EXTRA units).
    let fwd = view_x;
    let mut extra = 0.0f32;
    for p in parts.iter().filter(|p| p.class != SurfaceClass::Translucent) {
        for &v in p.vert_ids.iter().step_by(2) {
            let q = at(v) - c;
            let x = fwd + q.x;
            if x < 3.0 || q.y.abs() > 0.3 * x {
                continue;
            }
            let z = q.z - SIGHT_DROP;
            extra = extra.max(z + SIGHT_CLEAR * x);
        }
    }
    if env_on!("DXVIEW_SIGHTDUMP") {
        let mut bins = std::collections::BTreeMap::<i32, (f32, f32, f32)>::new();
        for p in parts.iter().filter(|p| p.class != SurfaceClass::Translucent) {
            for &v in p.vert_ids.iter() {
                let q = at(v) - c;
                let e = bins.entry(((fwd + q.x) / 2.0).floor() as i32).or_insert((f32::MIN, f32::MAX, f32::MIN));
                e.0 = e.0.max(q.z);
                e.1 = e.1.min(q.y);
                e.2 = e.2.max(q.y);
            }
        }
        for (b, (z, y0, y1)) in bins {
            println!("SIGHTDUMP x {} zmax {:.1} y {:.1}..{:.1}", b * 2, z - SIGHT_DROP, y0, y1);
        }
    }
    let extra = extra.clamp(0.0, SIGHT_MAX_EXTRA);
    if env_on!("DXVIEW_SIGHTLOG") {
        print!("SIGHT tip {:?} extra drop {extra:.2} ", c);
    }
    Some([c.x, c.y, c.z + extra])
}

/// How far an HDTP view model placed at `to` down the sights must be lowered so no solid part near the centre line
/// comes within SIGHT_CLEAR of the view's middle (at most SIGHT_MAX_EXTRA).
pub(super) fn hdtp_clearance(am: &AnimMesh, parts: &[MeshPart], scale: f32, to: Vec3) -> f32 {
    let Some(seq) = ["Still", "Idle1", "Idle"]
        .iter()
        .find_map(|n| am.seqs.iter().find(|s| s.name.eq_ignore_ascii_case(n)))
        .or_else(|| am.seqs.iter().find(|s| !s.name.eq_ignore_ascii_case("All")))
    else {
        return 0.0;
    };
    let (start, frames) = (seq.start_frame.max(0) as usize, seq.num_frames.max(1) as usize);
    let mut extra = 0.0f32;
    for p in parts.iter().filter(|p| p.class != SurfaceClass::Translucent) {
        for &v in p.vert_ids.iter().step_by(2) {
            let q = am.sample(start, frames, 0.0, v as usize);
            let x = to.x + q[0] * scale;
            let (y, z) = (to.y + q[1] * scale, to.z + q[2] * scale);
            if x < 3.0 || y.abs() > 0.3 * x {
                continue;
            }
            extra = extra.max(z + SIGHT_CLEAR * x);
        }
    }
    extra.clamp(0.0, SIGHT_MAX_EXTRA)
}

impl Held {
    /// What a Visible Attachments view model should show now.
    pub fn fitted(&self) -> crate::visattach::Fitted {
        Self::fitted_of(&self.stats, self.lasing)
    }
    pub fn fitted_of(stats: &WeaponStats, lasing: bool) -> crate::visattach::Fitted {
        crate::visattach::Fitted {
            silencer: stats.silenced,
            laser: stats.has_laser,
            lasing,
            scope: stats.has_scope && stats.kind != "WeaponRifle",
        }
    }
}

/// The class defaults for a view mesh drawn by a mod, and the muzzle-flash section (HDTP): a Visible Attachments
/// mesh drops the class's MultiSkins (they're for the pickup / third-person layout) and masks the sections of mods
/// not fitted; an HDTP weapon takes what its RenderOverlays sets before Super.RenderOverlays.
pub(super) fn view_defaults(
    stats: &WeaponStats,
    defaults: &[Property],
    f: crate::visattach::Fitted,
    loaded: bool,
) -> Option<(Vec<Property>, Option<u32>)> {
    let strip = |d: &[Property]| -> Vec<Property> { d.iter().filter(|p| !p.name.eq_ignore_ascii_case("MultiSkins")).cloned().collect() };
    let st = crate::hdtp::WeaponState {
        scope: stats.has_scope,
        silencer: f.silencer,
        laser: f.laser,
        lasing: f.lasing,
        ammo: stats.ammo_class.iter().cloned().collect(),
        loaded,
    };
    // Augmentique: the weapon skin chosen for this class fills the slots left empty (ApplyWeaponSkin).
    let skin = crate::augmentique::player_skin(&stats.class);
    if let Some((skins, muzzle)) = crate::hdtp::view_skins(&stats.class, &stats.view_mesh, &st) {
        // The class's own MultiSkins stay unless RenderOverlays sets the slot.
        let mut d = defaults.to_vec();
        crate::visattach::apply_skins(&mut d, &skins);
        return Some((d, muzzle));
    }
    if let Some(skins) = crate::visattach::skins_for(&stats.view_mesh, f) {
        let mut d = strip(defaults);
        crate::augmentique::apply_weapon_skin(&mut d, &stats.class, &skin, true);
        crate::visattach::apply_skins(&mut d, &skins);
        return Some((d, None));
    }
    let mut d = defaults.to_vec();
    crate::augmentique::apply_weapon_skin(&mut d, &stats.class, &skin, true);
    // A dark Dragon's Tooth (no bioenergy left): the blade sections masked out.
    if stats.kind == "WeaponNanoSword" && DTS_EMPTY.load(std::sync::atomic::Ordering::Relaxed) {
        let off: Vec<(u32, String)> = [1u32, 4, 5, 6, 7]
            .iter()
            .map(|&i| (i, "DeusExItems.Skins.PinkMaskTex".to_string()))
            .chain(std::iter::once((2, "DeusExItems.Skins.BlackMaskTex".to_string())))
            .collect();
        crate::visattach::apply_skins(&mut d, &off);
    }
    Some((d, None))
}

/// Enhancement: the Dragon's Tooth runs on bioenergy (setting DTSEnergy).
pub fn dts_energy() -> bool {
    setting!("DTSEnergy") > 0.5
}

/// Bioenergy the Dragon's Tooth takes: keeping the blade going for a swing, and cutting something with it.
pub(super) const DTS_SWING: f32 = 2.0;
pub(super) const DTS_CUT: f32 = 4.0;

/// The Dragon's Tooth blade is dark (no bioenergy left, with DTSEnergy on): set by weapon_system.
pub(super) static DTS_EMPTY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
