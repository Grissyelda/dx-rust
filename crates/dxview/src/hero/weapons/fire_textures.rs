//! Fire and water pictures that move by themselves.

use super::*;

/// Advance procedural textures at a steady rate and upload the new frames.
/// Which fire textures each material shows (cached per material; None = none).
#[derive(Default)]
pub struct FireUse {
    pub(super) std: std::collections::HashMap<AssetId<StandardMaterial>, Option<usize>>,
    pub(super) bsp: std::collections::HashMap<AssetId<crate::shadowlight::BspMaterial>, Option<usize>>,
    pub(super) anim: std::collections::HashMap<AssetId<crate::gpuanim::AnimMaterial>, Option<usize>>,
    pub(super) water: std::collections::HashMap<AssetId<crate::water::WaterMaterial>, Option<usize>>,
    /// Seconds since each fire texture was last on screen.
    pub(super) unseen: Vec<f32>,
    /// This frame: on screen / being simulated (buffers kept between frames).
    pub(super) seen: Vec<bool>,
    /// Textures whose new picture arrived this frame.
    pub(super) touched: Vec<bool>,
    /// The fire textures' images, to match materials against (rebuilt when the list changes).
    pub(super) index: std::collections::HashMap<AssetId<Image>, usize>,
}

/// A batch of fire textures stepped off the main thread: (slot, its image, the texture, its new picture).
pub(super) type FireBatch = Vec<(usize, AssetId<Image>, dx_level::firetex::FireTex, Vec<u8>)>;

pub(super) fn fire_of(index: &std::collections::HashMap<AssetId<Image>, usize>, m: &StandardMaterial) -> Option<usize> {
    [&m.base_color_texture, &m.emissive_texture].into_iter().flatten().find_map(|h| index.get(&h.id()).copied())
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn fire_texture_system(
    time: Res<Time>,
    mut acc: Local<f32>,
    mut assets: ResMut<RuntimeAssets>,
    mut images: ResMut<Assets<Image>>,
    mut bufs: Local<Vec<Vec<u8>>>,
    mut used: Local<FireUse>,
    mut pending: Local<Option<bevy::tasks::Task<FireBatch>>>,
    (std_mats, bsp_mats, anim_mats): (
        Res<Assets<StandardMaterial>>,
        Res<Assets<crate::shadowlight::BspMaterial>>,
        Res<Assets<crate::gpuanim::AnimMaterial>>,
    ),
    std_q: Query<(&ViewVisibility, &MeshMaterial3d<StandardMaterial>)>,
    bsp_q: Query<(&ViewVisibility, &MeshMaterial3d<crate::shadowlight::BspMaterial>)>,
    anim_q: Query<(&ViewVisibility, &MeshMaterial3d<crate::gpuanim::AnimMaterial>)>,
    // Classic water's WetTexture / WaveTexture simulations show on water sheets (water.rs material).
    (mut water_mats, water_q): (
        ResMut<Assets<crate::water::WaterMaterial>>,
        Query<(&ViewVisibility, &MeshMaterial3d<crate::water::WaterMaterial>)>,
    ),
) {
    let _prof = crate::prof::scope("weapons::fire_texture_system");
    const RATE: f32 = 1.0 / 40.0;
    let dt = time.delta_secs().min(0.25);
    // Only the fire textures something on screen shows (or showed in the last half second) are simulated: one
    // that's out of view keeps its state and goes on from there when seen again.
    let n = assets.fire.len();
    let u = &mut *used;
    if u.index.len() != n {
        u.index = assets.fire.iter().enumerate().map(|(i, (_, h))| (h.id(), i)).collect();
        u.std.clear();
        u.bsp.clear();
        u.anim.clear();
        u.water.clear();
        u.unseen = vec![0.0; n];
    }
    let mut seen = std::mem::take(&mut u.seen);
    seen.clear();
    seen.resize(n, false);
    if n > 0 {
        for (v, m) in &std_q {
            if v.get() {
                let k = *u.std.entry(m.0.id()).or_insert_with(|| std_mats.get(&m.0).and_then(|m| fire_of(&u.index, m)));
                if let Some(k) = k {
                    seen[k] = true;
                }
            }
        }
        for (v, m) in &bsp_q {
            if v.get() {
                let k = *u.bsp.entry(m.0.id()).or_insert_with(|| bsp_mats.get(&m.0).and_then(|m| fire_of(&u.index, &m.base)));
                if let Some(k) = k {
                    seen[k] = true;
                }
            }
        }
        for (v, m) in &anim_q {
            if v.get() {
                let k = *u.anim.entry(m.0.id()).or_insert_with(|| anim_mats.get(&m.0).and_then(|m| fire_of(&u.index, &m.base)));
                if let Some(k) = k {
                    seen[k] = true;
                }
            }
        }
        for (v, m) in &water_q {
            if v.get() && crate::water::shows_picture(m.0.id()) {
                let k = *u.water.entry(m.0.id()).or_insert_with(|| water_mats.get(&m.0).and_then(|m| fire_of(&u.index, &m.base)));
                if let Some(k) = k {
                    seen[k] = true;
                }
            }
        }
    }
    for (t, s) in u.unseen.iter_mut().zip(&seen) {
        *t = if *s { 0.0 } else { *t + dt };
    }
    if env_on!("DXVIEW_FIRELOG") {
        let names: Vec<usize> = (0..n).filter(|&k| seen[k]).collect();
        println!("FIRELOG fires {n} seen {names:?} water mats {} water meshes {}", u.water.len(), water_q.iter().count());
    }
    u.seen = seen;
    // (Materials made later - a weapon picked up, a copy for a screen effect - are looked up again now and then.)
    if (time.elapsed_secs() * 0.5).fract() < dt * 0.5 {
        u.std.retain(|_, v| v.is_some());
    }
    // The simulations run on the async pool, off the main thread (the harbour's 256 x 256 water sim takes about a
    // millisecond a step): a batch started now is picked up on a later frame. While a texture is out with its
    // batch, its slot holds a 1 x 1 stand-in; results for a texture that has gone (a new map) are dropped.
    if let Some(task) = pending.as_mut() {
        if let Some(done) = bevy::tasks::block_on(bevy::tasks::futures_lite::future::poll_once(task)) {
            *pending = None;
            bufs.resize_with(n, Vec::new);
            for (i, id, tex, mut out) in done {
                let Some(slot) = assets.fire.get_mut(i).filter(|(_, h)| h.id() == id) else { continue };
                slot.0 = tex;
                if let Some(mut img) = images.get_mut(id) {
                    match img.data.as_mut() {
                        Some(d) if d.len() == out.len() => std::mem::swap(d, &mut out),
                        _ => img.data = Some(std::mem::take(&mut out)),
                    }
                }
                bufs[i] = out;
                if let Some(t) = u.touched.get_mut(i) {
                    *t = true;
                }
            }
            // The water material isn't bindless: its bind group holds the texture view it was made with, and every
            // upload of a simulated picture comes back as a new texture - so a water material showing one is
            // prepared again with each step (the Classic water stood still on its first frame).
            let touched = &u.touched;
            let ids: Vec<AssetId<crate::water::WaterMaterial>> =
                u.water.iter().filter(|(_, k)| k.is_some_and(|k| touched.get(k).copied().unwrap_or(false))).map(|(id, _)| *id).collect();
            for id in ids {
                let _ = water_mats.get_mut(id);
            }
            u.touched.iter_mut().for_each(|t| *t = false);
        }
    }
    *acc += dt;
    if *acc < RATE || pending.is_some() {
        // (A batch still out: the time keeps adding up for the next, up to four steps.)
        *acc = acc.min(RATE * 4.0);
        return;
    }
    let steps = ((*acc / RATE) as u32).min(4);
    *acc -= steps as f32 * RATE;
    bufs.resize_with(n, Vec::new);
    u.touched.resize(n, false);
    let mut batch = Vec::new();
    for (i, ((slot, h), out)) in assets.fire.iter_mut().zip(bufs.iter_mut()).enumerate() {
        if u.unseen.get(i).is_none_or(|t| *t >= 0.5) || slot.width <= 1 && slot.height <= 1 {
            continue;
        }
        let tex = std::mem::replace(slot, dx_level::firetex::FireTex::new(1, 1, &[], [[0; 4]; 256], 255, false, 1));
        batch.push((i, h.id(), tex, std::mem::take(out)));
    }
    if batch.is_empty() {
        return;
    }
    *pending = Some(bevy::tasks::AsyncComputeTaskPool::get().spawn(async move {
        for (_, _, tex, out) in batch.iter_mut() {
            for _ in 0..steps {
                tex.step();
            }
            tex.rgba(out);
        }
        batch
    }));
}
