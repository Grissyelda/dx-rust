//! Where the weapon sits in view, how it sways, how it is lit.

use super::*;

/// The view model's vertices for its clip's current frame (see the comments inside).
pub(super) fn pose_view_model(h: &mut Held, meshes: &mut Assets<Mesh>, dt: f32) {
    // Animate the view model (only when the pose changed since the last write). A new sequence (or a one-shot one
    // started again: the next shot, swing or fidget) eases in from the pose on screen over TWEEN seconds, as the
    // original's TweenAnim / blended PlayAnim did, instead of snapping to its first frame.
    let f = h.clip.frame();
    let f_used = if h.clip.looping { f } else { f.min(h.clip.frames as f32 - 1.001) };
    let pose = (h.clip.start, h.clip.frames, (f_used * 1000.0) as u32);
    if let Some(last) = h.last_pose {
        let restarted = !h.clip.looping && pose.2 + 500 < last.2;
        if ((last.0, last.1) != (pose.0, pose.1) || restarted)
            && h.shown.len() == h.parts.len() {
                h.tween = Some((std::mem::take(&mut h.shown), 0.0));
                // Smooth Animation: a different sequence eases in a little longer (a shot restarting keeps it short).
                h.tween_len = if crate::actors::smooth_on() && !restarted { SMOOTH_VIEW_TWEEN } else { VIEW_TWEEN };
            }
    }
    let mut tween_k = None;
    if let Some((_, t)) = h.tween.as_mut() {
        *t += dt;
        let x = (*t / h.tween_len.max(0.01)).min(1.0);
        tween_k = Some(x * x * (3.0 - 2.0 * x));
        if x >= 1.0 {
            h.tween = None;
        }
    }
    let pose_changed = h.last_pose != Some(pose) || tween_k.is_some();
    h.last_pose = Some(pose);
    if pose_changed {
        let mut shown = std::mem::take(&mut h.shown);
        shown.resize(h.parts.len(), Vec::new());
        for (pi, hm) in h.handles.iter().enumerate() {
            let part = &h.parts[pi];
            let out = &mut shown[pi];
            out.clear();
            out.extend(part.vert_ids.iter().map(|&v| {
                let p = h.mesh.sample(h.clip.start, h.clip.frames, f_used, v as usize);
                view_to_cam([p[0] * h.stats.view_scale, p[1] * h.stats.view_scale, p[2] * h.stats.view_scale])
            }));
            if let (Some(k), Some((from, _))) = (tween_k, h.tween.as_ref()) {
                if let Some(a) = from.get(pi).filter(|a| a.len() == out.len()) {
                    for (o, a) in out.iter_mut().zip(a) {
                        for c in 0..3 {
                            o[c] = a[c] + (o[c] - a[c]) * k;
                        }
                    }
                }
            }
            if let Some(mut m) = meshes.get_mut(hm) {
                m.insert_attribute(Mesh::ATTRIBUTE_POSITION, out.clone());
            }
        }
        h.shown = shown;
    }
}

/// The view model's vertex colours from the lights round the eye.
/// Material properties of the first-person models (ours, enhancement Material Properties, setting MaterialSheen):
/// (strength, shininess) of a specular highlight by the texture's name - gun metal shines, plastics less, gloves
/// and skin hardly; None = matte (paper, cloth, glowing effects).
pub(super) fn spec_of(tex: &str) -> Option<[f32; 2]> {
    let t = tex.to_ascii_lowercase();
    let name = t.rsplit('.').next().unwrap_or(&t);
    if name.contains("sfx") || name.contains("blade") || name.contains("fx") || name.contains("mask") {
        return None;
    }
    if name.contains("hand") || name.contains("glove") || name.contains("skin") || name.contains("fem") {
        return Some([0.08, 6.0]);
    }
    if ["medkit", "medi", "biocell", "flare", "soda", "candy", "chips", "cigarette", "binocular", "goggle", "datacube", "nanokey", "vial"]
        .iter()
        .any(|k| name.contains(k))
    {
        return Some([0.3, 18.0]);
    }
    if ["wood", "cloth", "paper", "leather"].iter().any(|k| name.contains(k)) {
        return Some([0.06, 4.0]);
    }
    Some([0.55, 30.0])
}

pub(super) static VIEW_SPEC: std::sync::Mutex<Option<HashMap<AssetId<Mesh>, [f32; 2]>>> = std::sync::Mutex::new(None);

pub fn material_sheen() -> bool {
    setting!("MaterialSheen") > 0.5
}

/// The specular highlights on a view-model part (Blinn-Phong per vertex from the lights round the player, the
/// posed model's own normals, seen from the eye), added to its diffuse colours.
pub(super) fn add_sheen(cols: &mut [[f32; 4]], part: &MeshPart, shown: &[[f32; 3]], to_world: &Transform, sp: [f32; 2], lights: &[dx_level::lighting::LightInfo], eye: Vec3) {
    if shown.len() != cols.len() {
        return;
    }
    let mut nrm = vec![Vec3::ZERO; shown.len()];
    for t in part.indices.chunks(3) {
        let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
        let (Some(pa), Some(pb), Some(pc)) = (shown.get(a), shown.get(b), shown.get(c)) else { continue };
        let n = (Vec3::from(*pb) - Vec3::from(*pa)).cross(Vec3::from(*pc) - Vec3::from(*pa));
        for i in [a, b, c] {
            nrm[i] += n;
        }
    }
    let ue = |v: Vec3| Vec3::new(v.x, v.z, v.y);
    let eye_u = ue(eye) / dx_level::METERS_PER_UNIT;
    let near: Vec<&dx_level::lighting::LightInfo> =
        lights.iter().filter(|l| Vec3::from(l.pos).distance(eye_u) < l.radius + 128.0).collect();
    if near.is_empty() {
        return;
    }
    for (i, c) in cols.iter_mut().enumerate() {
        let p = ue(to_world.transform_point(Vec3::from(shown[i]))) / dx_level::METERS_PER_UNIT;
        let mut n = ue(to_world.rotation * nrm[i]).normalize_or_zero();
        let v = (eye_u - p).normalize_or_zero();
        // Facing the eye (the mirrored axes can turn the winding round).
        if n.dot(v) < 0.0 {
            n = -n;
        }
        let mut add = Vec3::ZERO;
        for l in &near {
            let to = Vec3::from(l.pos) - p;
            let d = to.length();
            if d >= l.radius {
                continue;
            }
            let ld = to / d.max(1e-3);
            if n.dot(ld) <= 0.0 {
                continue;
            }
            let hv = (ld + v).normalize_or_zero();
            let k = n.dot(hv).max(0.0).powf(sp[1]) * (1.0 - d / l.radius) * sp[0];
            add += Vec3::from(l.color) * k;
        }
        for ch in 0..3 {
            c[ch] += add[ch] * dx_level::lighting::LIGHT_GAIN * 0.5;
        }
    }
}

pub(super) fn light_view_model(h: &mut Held, meshes: &mut Assets<Mesh>, level: &dx_level::Level, eye_bevy: Vec3, cam_rot: Quat, root: &Transform, dt: f32) {
    // Light the weapon from the static lights around the player a few times a second (every frame while a
    // dynamic light such as a muzzle flash or the flashlight is on).
    h.relight -= dt;
    // A dynamic light near enough to matter (a lamp across the map used to relight - and re-upload - the view
    // model every frame).
    let eye_now = bevy_to_ue(eye_bevy.to_array());
    let dyn_on = crate::dynlight::with_current(|c| {
        c.iter().any(|l| {
            let d2 = (0..3).map(|k| (l.pos[k] - eye_now[k]).powi(2)).sum::<f32>();
            d2 < (l.radius + 96.0).powi(2)
        })
    });
    if h.relight <= 0.0 || (dyn_on && h.relight <= 0.15) {
        h.relight = 0.2;
        let eye = bevy_to_ue(eye_bevy.to_array());
        let all = crate::dynlight::lights(&level.lights);
        let sheen = material_sheen();
        // The view model's own space -> world (Bevy): the camera's turn about the eye, then the model's place.
        let to_world = Transform::from_translation(eye_bevy).with_rotation(cam_rot) * *root;
        for (pi, hm) in h.handles.iter().enumerate() {
            if let Some(mut m) = meshes.get_mut(hm) {
                let c = light_part(&h.parts[pi], eye, [0, 0, 0], 1.0, &all);
                // Never fully black: Deus Ex lights the weapon with a minimum glow.
                let mut c: Vec<[f32; 4]> = c
                    .into_iter()
                    .map(|x| [x[0].max(0.06), x[1].max(0.06), x[2].max(0.06), 1.0])
                    .collect();
                if sheen {
                    if let (Some(sp), Some(shown)) = (VIEW_SPEC.lock().ok().and_then(|g| g.as_ref()?.get(&hm.id()).copied()), h.shown.get(pi)) {
                        add_sheen(&mut c, &h.parts[pi], shown, &to_world, sp, &all, eye_bevy);
                    }
                }
                m.insert_attribute(Mesh::ATTRIBUTE_COLOR, c);
            }
        }
    }
}

/// The weapon skill (GetWeaponSkill) and the view model's place: Weapon.SetHand / Inventory.CalcDrawOffset, Modern
/// Aiming's sights, the Diegetic Scope's eyepiece, weapon inertia. Returns the scope eyepiece when the eye
/// is in it (for the lens, placed after the pose).
// The weapon in the player's hand sits at its PlayerViewOffset from the eye, turned with the view (pawns hold
// theirs at the hand: npc_weapon_models).
// uc: DeusExWeapon.CalcDrawOffset
pub(super) fn place_view_model(h: &mut Held, cx: &WeaponCx, root: &mut Transform) {
    let (cam, zoom, dt) = (cx.cam, &cx.zoom, cx.dt);
    // GetWeaponSkill: the governing skill's value plus the Targeting aug's.
    h.stats.skill = h
        .stats
        .governing_skill
        .as_deref()
        // uc: DeusExWeapon.GetWeaponSkill (the governing skill's value plus the Targeting aug's)
        .map_or(0.0, crate::abilities::skill)
        + crate::abilities::aug("AugTarget").unwrap_or(0.0)
        // The Nameless Mod's Faithful weapons get better with their kills (-0.34 a level).
        - 0.34 * crate::legendary::faith_level(&h.stats.class) as f32;
    // View model placement: Weapon.SetHand scales PlayerViewOffset by 100, then Inventory.CalcDrawOffset uses
    // 0.9 / FOV of it, plus the walk bob damped by BobDamping (0.96). The camera itself already carries the full
    // walk bob, and the view model is drawn relative to the camera, so only the difference shows: the weapon lags
    // the head bob by 4% sideways and ~2% vertically.
    let k = 0.9 / DEFAULT_FOV * 100.0;
    let bob = cx.player.view.walk_bob;
    let r = cam.right().as_vec3();
    let damping = 0.96f32;
    let side = (bob.x * r.x as f64 + bob.y * r.z as f64) as f32 * (damping - 1.0);
    let up = (0.45 + 0.55 * damping - 1.0) * bob.z as f32;
    // Right-handed (Handedness -1): Weapon.SetHand mirrors a weapon's Y offset to the right side of the view.
    // Pickups (tools, medkits, bodies) have no SetHand, so their offset is used as it is (+Y is already right).
    let ysign = if h.stats.item || h.stats.class == "POVCorpse" {
        1.0
    } else {
        -1.0
    };
    let mut off = [
        h.stats.view_offset[0] * k,
        ysign * h.stats.view_offset[1] * k + side,
        h.stats.view_offset[2] * k + up,
    ];
    // Modern Aiming: down the sights the weapon comes in to the middle of the view, raised to the eye.
    let ads = crate::aimmode::ads();
    if ads > 0.0 {
        let e = ads * ads * (3.0 - 2.0 * ads);
        // HDTP models carry their sights on the centre line; an original model is moved so its barrel's tip lies
        // just under the middle of the view (Held::sight).
        let to = match h.sight {
            Some(m) => [off[0] * 0.9, -m[1], -m[2] - SIGHT_DROP],
            None => [off[0] * 0.85, 0.0, off[2] * 0.5 + 1.5 - h.sight_drop],
        };
        for k in 0..3 {
            off[k] += (to[k] - off[k]) * e;
        }
    }
    // Melee Bash: the swing's arc. (DXVIEW_BASH_POSE=<secs>: held at that point of the swing, for screenshots.)
    let posed = env_val!("DXVIEW_BASH_POSE").and_then(|v| v.parse::<f32>().ok()).filter(|_| h.state == WState::Idle);
    let bash_turn = h.bash.or(posed).map(|t| {
        let (o, r) = bash_arc(t);
        off[0] += o[0];
        off[1] *= 1.0 - o[1];
        off[2] += o[2];
        Quat::from_rotation_y(r[0]) * Quat::from_rotation_x(r[1]) * Quat::from_rotation_z(r[2])
    });
    root.translation = Vec3::from(view_to_cam(off));
    root.rotation = bash_turn.unwrap_or(Quat::IDENTITY);
    // Setting WeaponInertia: the weapon hangs on a spring, so a turn drags it behind and stopping lets it swing past a
    // little and settle. Not while zoomed or reloading; a new weapon starts still.
    {
        struct Sway {
            class: u64,
            view: Quat,
            /// Turned by (radians about the view's axes), and how fast.
            x: Vec3,
            v: Vec3,
        }
        static SWAY: std::sync::Mutex<Option<Sway>> = std::sync::Mutex::new(None);
        if let Ok(mut c) = SWAY.lock() {
            let class = crate::util::fnv1a(&h.stats.class);
            let on = setting!("WeaponInertia") > 0.5 && zoom.0.is_none() && h.state != WState::Reloading;
            let mut s = c.take().filter(|s| on && s.class == class).unwrap_or(Sway { class, view: cam.rotation, x: Vec3::ZERO, v: Vec3::ZERO });
            if on && dt > 0.0 {
                // How fast the view turns, in its own axes; the weapon is dragged the other way.
                let turn = (s.view.inverse() * cam.rotation).to_scaled_axis() / dt;
                let want = (-turn * SWAY_LAG).clamp_length_max(SWAY_MAX);
                // (Small steps: the spring behaves the same at any frame rate.)
                let steps = (dt / 0.004).ceil().clamp(1.0, 25.0);
                let step = (dt / steps).min(0.004);
                for _ in 0..steps as u32 {
                    s.v += ((want - s.x) * SWAY_K - s.v * SWAY_DAMP) * step;
                    s.x += s.v * step;
                }
                s.x = s.x.clamp_length_max(SWAY_MAX);
                let rel = Quat::from_scaled_axis(s.x);
                root.translation = rel * root.translation;
                root.rotation = rel * root.rotation;
            }
            s.view = cam.rotation;
            *c = Some(s);
        }
    }
    // Modern Aiming: the weapon points where the shot will go.
    if crate::aimmode::on() {
        let r = crate::aimmode::view_rotation();
        root.translation = r * root.translation;
        root.rotation = r * root.rotation;
    }
}

/// Weapons that light what's round them in hand: the Dragon's Tooth's blade, and (Emissive Surfaces) the riot
/// prod's arcs.
pub(super) fn blade_lights(h: &Held, cam: &Transform, time: &Time) {
    // The Nameless Mod's Legendary mode: a Luminous weapon glows in hand (LightBrightness 224, hue 160,
    // saturation 255, radius 8).
    if crate::legendary::has(h.stats.legendary, crate::legendary::att::LUMINOUS) && matches!(h.state, WState::Idle | WState::Firing) && !crate::consys::third_person() {
        let at = cam.translation + cam.forward().as_vec3() * 0.45 + cam.right().as_vec3() * 0.15;
        let ue = bevy_to_ue(at.to_array());
        crate::dynlight::hold(0xD75_0002, DVec3::new(ue[0] as f64, ue[1] as f64, ue[2] as f64), crate::dynlight::Spec::new(160, 255, 224, 8.0), 0.0);
    }
    // WeaponNanoSword: in hand (state Idle and swinging; not while drawn or put away) the blade lights what's round
    // it - LT_Steady, hue 160, saturation 64, brightness 224, radius 4, LE_WateryShimmer. Dark with Dragon's Tooth
    // Uses Bioenergy and no energy left.
    if h.stats.kind == "WeaponNanoSword"
        && matches!(h.state, WState::Idle | WState::Firing)
        && !DTS_EMPTY.load(std::sync::atomic::Ordering::Relaxed)
        && !crate::consys::third_person()
    {
        let f = cam.forward().as_vec3();
        let at = cam.translation + f * 0.45 + cam.right().as_vec3() * 0.15;
        let ue = bevy_to_ue(at.to_array());
        crate::dynlight::hold(0xD75_0000, DVec3::new(ue[0] as f64, ue[1] as f64, ue[2] as f64), crate::dynlight::Spec::new(160, 64, 224, 4.0), 0.08);
    }
    // Emissive Surfaces: the riot prod's arcs light what's round its tip (a dim blue-white flicker), like the
    // Dragon's Tooth's blade does in the original.
    if h.stats.kind == "WeaponProd"
        && matches!(h.state, WState::Idle | WState::Firing)
        && crate::relight::emissive_on()
        && !crate::consys::third_person()
    {
        let f = cam.forward().as_vec3();
        let at = cam.translation + f * 0.55 + cam.right().as_vec3() * 0.12 - cam.up().as_vec3() * 0.05;
        let ue = bevy_to_ue(at.to_array());
        let t = time.elapsed_secs();
        let flick = 0.75 + 0.25 * ((t * 23.0).sin() * (t * 7.3).cos()).abs();
        let firing = matches!(h.state, WState::Firing);
        let bri = ((if firing { 200.0 } else { 70.0 }) * flick) as u8;
        crate::dynlight::hold(0x9D0_0000, DVec3::new(ue[0] as f64, ue[1] as f64, ue[2] as f64), crate::dynlight::Spec::new(150, 96, bri, if firing { 4.0 } else { 2.5 }), 0.08);
    }
}
