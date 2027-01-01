//! ChargedPickup (hazmat suit, ballistic armor, rebreather, tech goggles, thermoptic camo). Using one from the
//! belt turns it on (they are all bOneUseOnly: it leaves the hand and the inventory), then it drains
//! 4 x skill value of Charge every 0.1 s (untrained Environmental Training = 1.0) until it is used up.
//! DXReduceDamage: an active hazmat suit takes gas/poison/radiation damage down to 0.75 x skill, ballistic armor
//! takes shots and explosions down to 0.5 x skill. Tech goggles turn on the light-amplification box in the middle
//! of the screen (AugmentationDisplayWindow, vision level 0: SolidGreen modulated twice, "LightAmp Active").

use crate::ai::PlayerHealth;
use crate::movers::HudMessage;
use crate::{FlyCam, SkyCam};
use bevy::{camera::visibility::NoFrustumCulling, prelude::*};

pub struct Charged {
    pub class: String,
    pub charge: f32,
    pub max: f32,
    /// Drain per 0.1 s.
    pub drain: f32,
    pub expire: String,
    pub loop_snd: Option<String>,
    pub deactivate_snd: Option<String>,
    /// It stays in the inventory, and its charge with it (gear.rs).
    pub kept: bool,
    /// What gear.rs last wrote on the item.
    pub seen: f32,
}

#[derive(Resource, Default)]
pub struct ActiveCharged(pub Vec<Charged>);

/// Extra charge to take off an active pickup (perk Blast Padding: the armour pays for the blast it soaks up).
static DRAIN: std::sync::Mutex<Vec<(String, f32)>> = std::sync::Mutex::new(Vec::new());

/// uc: ChargedPickup.CalcChargeDrain
pub fn drain(class: &str, amount: f32) {
    if let Ok(mut d) = DRAIN.lock() {
        d.push((class.to_string(), amount));
    }
}

pub fn is_charged(class: &str) -> bool {
    matches!(
        class,
        "HazMatSuit" | "BallisticArmor" | "Rebreather" | "TechGoggles" | "AdaptiveArmor"
    ) || crate::tnmitems::is_charged(class)
}

impl ActiveCharged {
    /// Turn one on. Returns false if one of that kind is already running.
    pub fn activate(&mut self, class: &str, defaults: &[unreal_pkg::props::Property]) -> bool {
        use unreal_pkg::props::{find, Value};
        // (The Nameless Mod's own charged pickups under one spelling.)
        let class = if crate::tnmitems::is_charged(class) { crate::tnmitems::charged_name(class) } else { class };
        if self.0.iter().any(|c| c.class == class) {
            return false;
        }
        let charge = match find(defaults, "Charge") {
            Some(Value::Int(n)) => *n as f32,
            _ => 500.0,
        };
        // ChargedPickup: drain = 4 x the value of skillNeeded (Environmental Training).
        let skill = match find(defaults, "skillNeeded") {
            Some(Value::Path(p)) => crate::abilities::skill(p.rsplit('.').next().unwrap_or(p)),
            _ => 1.0,
        };
        let s = |n: &str| match find(defaults, n) {
            Some(Value::Str(v)) => v.clone(),
            _ => String::new(),
        };
        // ChargedPickup.BeginState (Activated): ActivateSound, then LoopSound as the AmbientSound.
        if let Some(snd) = crate::sound::prop(defaults, "ActivateSound") {
            crate::sound::play_player(&snd, 1.0, 0.0);
        }
        self.0.push(Charged {
            class: class.to_string(),
            charge,
            max: charge,
            drain: 4.0 * skill,
            expire: s("ExpireMessage"),
            loop_snd: crate::sound::prop(defaults, "LoopSound"),
            deactivate_snd: crate::sound::prop(defaults, "DeActivateSound"),
            kept: false,
            seen: 0.0,
        });
        true
    }
    /// Put on gear that is kept (gear.rs looks after it, its sounds and its end).
    pub fn wear(&mut self, class: &str, defaults: &[unreal_pkg::props::Property], charge: f32, max: f32, drain: f32) {
        let expire = match unreal_pkg::props::find(defaults, "ExpireMessage") {
            Some(unreal_pkg::props::Value::Str(v)) => v.clone(),
            _ => String::new(),
        };
        self.0.push(Charged { class: class.to_string(), charge, max, drain, expire, loop_snd: crate::sound::prop(defaults, "LoopSound"), deactivate_snd: None, kept: true, seen: charge });
    }
    pub fn has(&self, class: &str) -> bool {
        self.0.iter().any(|c| c.class == class)
    }
}

#[derive(Component)]
pub struct GogglesQuad(bool);
#[derive(Component)]
pub struct GogglesFrame;

pub fn spawn_goggles(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
) {
    // Two quads in front of the eye: one multiplies the view by pure green, one adds a little green so dark areas
    // come up (the original modulates by SolidGreen twice, which brightens green fourfold).
    let quad = meshes.add(Rectangle::new(1.0, 1.0));
    let mul = materials.add(StandardMaterial {
        base_color: Color::srgb(0.15, 1.0, 0.15),
        unlit: true,
        alpha_mode: AlphaMode::Multiply,
        depth_bias: 1.0e6,
        double_sided: true,
        cull_mode: None,
        ..default()
    });
    let add = materials.add(StandardMaterial {
        base_color: Color::srgb(0.0, 0.07, 0.0),
        unlit: true,
        alpha_mode: AlphaMode::Add,
        depth_bias: 1.0e6,
        double_sided: true,
        cull_mode: None,
        ..default()
    });
    commands.spawn((
        Mesh3d(quad.clone()),
        MeshMaterial3d(mul),
        Transform::default(),
        Visibility::Hidden,
        NoFrustumCulling,
        GogglesQuad(false),
    ));
    commands.spawn((
        Mesh3d(quad),
        MeshMaterial3d(add),
        Transform::default(),
        Visibility::Hidden,
        NoFrustumCulling,
        GogglesQuad(true),
    ));
    commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                left: Val::Percent(25.0),
                top: Val::Percent(25.0),
                width: Val::Percent(50.0),
                height: Val::Percent(50.0),
                border: UiRect::all(Val::Px(2.0)),
                padding: UiRect::all(Val::Px(6.0)),
                ..default()
            },
            BorderColor::all(Color::srgba(0.0, 0.0, 0.0, 0.8)),
            Visibility::Hidden,
            GogglesFrame,
        ));
    // ("LightAmp Active" is drawn in the original font by augdisplay::aug_text_system.)
}

#[allow(clippy::too_many_arguments)]
/// uc: ChargedPickup.ChargedPickupBegin
/// uc: ChargedPickup.ChargedPickupEnd
/// uc: ChargedPickup.ChargedPickupUpdate
/// uc: ChargedPickup.UsedUp
/// uc: ChargedPickup.GetCurrentCharge
/// uc: ChargedPickup.IsActive
/// uc: ChargedPickup.Activated.Timer
/// uc: ChargedPickup.Activated.BeginState
/// uc: ChargedPickup.Activated.EndState
/// uc: ChargedPickup.Activated.Activate
/// uc: TechGoggles.ChargedPickupBegin
/// uc: TechGoggles.ChargedPickupEnd
pub fn charged_system(
    time: Res<Time>,
    mut active: ResMut<ActiveCharged>,
    mut ph: ResMut<PlayerHealth>,
    mut hud: ResMut<HudMessage>,
    cam: Single<(&Transform, &Projection), (With<FlyCam>, Without<SkyCam>, Without<GogglesQuad>)>,
    mut quads: Query<(&GogglesQuad, &mut Transform, &mut Visibility), Without<FlyCam>>,
    mut frame: Single<&mut Visibility, (With<GogglesFrame>, Without<GogglesQuad>)>,
) {
    let _prof = crate::prof::scope("charged::charged_system");
    let dt = time.delta_secs();
    // Developer aid: DXVIEW_FX="drunk,goggles" forces those screen effects on (for screenshots).
    if let Some(fx) = env_val!("DXVIEW_FX") {
        if fx.contains("drunk") {
            ph.drug_timer = ph.drug_timer.max(10.0);
        }
        if fx.contains("goggles") && !active.has("TechGoggles") {
            active.0.push(Charged {
                class: "TechGoggles".into(),
                charge: 1.0e9,
                max: 1.0e9,
                drain: 0.0,
                expire: String::new(),
                loop_snd: None,
                deactivate_snd: None,
                kept: false,
            seen: 0.0,
            });
        }
    }
    let mut expired = Vec::new();
    let extra = DRAIN.lock().map(|mut d| std::mem::take(&mut *d)).unwrap_or_default();
    for c in active.0.iter_mut() {
        c.charge -= c.drain * 10.0 * dt;
        for (class, n) in &extra {
            if *class == c.class {
                c.charge -= n;
            }
        }
        if c.charge <= 0.0 && c.kept {
            c.charge = 0.0;
        } else if c.charge <= 0.0 {
            expired.push(c.expire.clone());
            if let Some(snd) = &c.deactivate_snd {
                crate::sound::play_player(snd, 1.0, 0.0);
            }
        } else if let Some(snd) = &c.loop_snd {
            crate::sound::hold(crate::sound::key_of(&c.class), snd, None, 0.7, 825.0, 1.0);
        }
    }
    active.0.retain(|c| c.charge > 0.0 || c.kept);
    if let Some(m) = expired.into_iter().next() {
        hud.text = m;
        hud.time_left = 3.0;
    }
    if ph.dead {
        active.0.clear();
    }
    ph.hazmat = active.has("HazMatSuit");
    ph.armor = active.has("BallisticArmor");
    ph.camo = active.has("AdaptiveArmor");
    ph.rebreather = active.has("Rebreather");
    if crate::tnmmode::active() {
        crate::tnmitems::set_running(active.has("GasMask"), active.has("DuoDamage"), active.has("LollerSkates"), &mut ph);
    }

    // Tech goggles: the light-amplification box covers the middle half of the screen.
    // AugVision (Vision Enhancement) draws the same light-amplification box (DrawVisionAugmentation, level 0).
    GOGGLES_ON.store(active.has("TechGoggles") && !ph.dead, std::sync::atomic::Ordering::Relaxed);
    let goggles =
        (active.has("TechGoggles") || crate::abilities::aug_active("AugVision")) && !ph.dead && !crate::vision::active();
    **frame = if goggles {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    };
    let (ctf, proj) = *cam;
    let (vfov, aspect) = match proj {
        Projection::Perspective(p) => (p.fov, p.aspect_ratio),
        _ => (1.2, 1.7),
    };
    let d = 0.1f32;
    let h = 2.0 * d * (vfov * 0.5).tan();
    for (q, mut tf, mut vis) in &mut quads {
        *vis = if goggles {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        if goggles {
            tf.translation = ctf.translation + *ctf.forward() * (d + if q.0 { 0.0 } else { 0.001 });
            tf.rotation = ctf.rotation;
            tf.scale = Vec3::new(h * aspect * 0.5, h * 0.5, 1.0);
        }
    }
}

static GOGGLES_ON: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Tech goggles are on (counters.rs: they show a cloaked rival close in).
pub fn goggles_on() -> bool {
    GOGGLES_ON.load(std::sync::atomic::Ordering::Relaxed)
}
