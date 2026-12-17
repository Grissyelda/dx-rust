//! The driver's pipeline cache kept on disk between runs (Vulkan: Windows, Linux, Steam Deck, Android).
//!
//! Every shader pipeline Bevy builds is compiled by the GPU driver, which is slow on phones (a new map's materials
//! held the loading screen for seconds) and on first runs anywhere. wgpu can hand the driver a cache to fill and
//! read; the vendored bevy_render passes `DRIVER_PIPELINE_CACHE` to every pipeline. This module makes that cache
//! when the render device exists (from the file the last run saved), and writes it back while the game runs: after
//! the pipelines have gone quiet, when the app goes to the background and when it exits.
//!
//! File: `<data>/cache/pipelines/<adapter key>.bin` with our own header (magic, length, checksum), so a cut-short or
//! damaged file is never handed to the driver. The driver also checks the data is its own (device, driver version)
//! and starts empty otherwise. Off with `pipeline_cache=0` in gpu.txt or `DXVIEW_NO_PIPECACHE=1`.

use bevy::prelude::*;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

const MAGIC: &[u8; 8] = b"DXRPC001";
static PATH: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
/// Size of the data last written (or read), to skip saves that would write the same thing.
static LAST_LEN: AtomicUsize = AtomicUsize::new(0);
static SAVING: AtomicBool = AtomicBool::new(false);

pub struct PipeCachePlugin;

impl Plugin for PipeCachePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Last, save_system);
    }

    fn finish(&self, app: &mut App) {
        if env_on!("DXVIEW_NO_PIPECACHE") || !crate::gpuinit::choices().pipeline_cache {
            return;
        }
        let Some(dev) = app.world().get_resource::<bevy::render::renderer::RenderDevice>() else { return };
        let Some(info) = app.world().get_resource::<bevy::render::renderer::RenderAdapterInfo>() else { return };
        let device = dev.wgpu_device();
        if !device.features().contains(wgpu::Features::PIPELINE_CACHE) {
            return;
        }
        let Some(key) = wgpu::util::pipeline_cache_key(&info.0) else { return };
        let path = unreal_pkg::paths::data_dir().join("cache").join("pipelines").join(format!("{key}.bin"));
        // The last run died while starting: a driver handed back a cache it can't read may crash outright, so the
        // saved one goes and this run goes without (the next run starts a fresh one).
        if crate::crash::crashed_while_starting() {
            let _ = std::fs::remove_file(&path);
            crate::platform::note("gpu: pipeline cache dropped and off this run (the last run crashed while starting)");
            return;
        }
        let data = std::fs::read(&path).ok().and_then(|b| unwrap(&b).map(<[u8]>::to_vec));
        let had = data.as_ref().map_or(0, Vec::len);
        LAST_LEN.store(had, Ordering::Relaxed);
        // SAFETY: `data` is only ever bytes that `PipelineCache::get_data` returned in an earlier run, written by
        // `save` below and checked against its checksum here; the driver checks they're its own.
        let cache = unsafe {
            device.create_pipeline_cache(&wgpu::PipelineCacheDescriptor {
                label: Some("dxrust pipelines"),
                data: data.as_deref(),
                fallback: true,
            })
        };
        if bevy::render::render_resource::DRIVER_PIPELINE_CACHE.set(cache).is_ok() {
            let _ = PATH.set(path);
            let line = format!("gpu: pipeline cache on ({had} bytes from the last run)");
            println!("{line}");
            crate::platform::note(&line);
        }
    }
}

/// FNV-1a over the bytes.
fn checksum(b: &[u8]) -> u64 {
    b.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, &x| (h ^ x as u64).wrapping_mul(0x0100_0000_01b3))
}

/// The cache bytes from a saved file, if the header and checksum hold.
fn unwrap(b: &[u8]) -> Option<&[u8]> {
    if b.len() < 24 || &b[..8] != MAGIC {
        return None;
    }
    let len = u64::from_le_bytes(b[8..16].try_into().ok()?) as usize;
    let sum = u64::from_le_bytes(b[16..24].try_into().ok()?);
    let body = b.get(24..24 + len)?;
    (b.len() == 24 + len && checksum(body) == sum).then_some(body)
}

fn wrap(body: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(body.len() + 24);
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&(body.len() as u64).to_le_bytes());
    out.extend_from_slice(&checksum(body).to_le_bytes());
    out.extend_from_slice(body);
    out
}

/// Writes the cache on a thread (written to a temporary file, then renamed over the old one).
fn save(why: &str) {
    let (Some(path), Some(cache)) = (PATH.get(), bevy::render::render_resource::DRIVER_PIPELINE_CACHE.get()) else {
        return;
    };
    if SAVING.swap(true, Ordering::AcqRel) {
        return;
    }
    let now = why == "exit";
    let why = why.to_string();
    let run = move || {
        if let Some(data) = cache.get_data() {
            if data.len() != LAST_LEN.load(Ordering::Relaxed) {
                let tmp = path.with_extension("tmp");
                let ok = path.parent().is_some_and(|d| std::fs::create_dir_all(d).is_ok())
                    && std::fs::write(&tmp, wrap(&data)).is_ok()
                    && std::fs::rename(&tmp, path).is_ok();
                if ok {
                    LAST_LEN.store(data.len(), Ordering::Relaxed);
                    println!("gpu: pipeline cache saved ({} bytes, {why})", data.len());
                }
            }
        }
        SAVING.store(false, Ordering::Release);
    };
    if now {
        run();
    } else {
        std::thread::spawn(run);
    }
}

/// Saves once the pipelines have been quiet for a few seconds after new ones were built, when the app goes to the
/// background, and on exit.
fn save_system(time: Res<Time<Real>>, mut exit: MessageReader<AppExit>, mut st: Local<(f32, bool, bool)>) {
    if PATH.get().is_none() {
        return;
    }
    if exit.read().next().is_some() {
        save("exit");
        return;
    }
    let bg = crate::platform::backgrounded();
    if bg && !st.2 {
        save("background");
    }
    st.2 = bg;
    if crate::remaster::pipelines_waiting() > 0 {
        st.0 = 0.0;
        st.1 = true;
        return;
    }
    if st.1 {
        st.0 += time.delta_secs();
        if st.0 > 4.0 {
            st.1 = false;
            save("pipelines quiet");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrap_round_trips_and_rejects_damage() {
        let body = b"driver bytes".to_vec();
        let w = wrap(&body);
        assert_eq!(unwrap(&w), Some(&body[..]));
        let mut bad = w.clone();
        *bad.last_mut().unwrap() ^= 1;
        assert_eq!(unwrap(&bad), None);
        assert_eq!(unwrap(&w[..w.len() - 1]), None);
        assert_eq!(unwrap(b"short"), None);
    }
}
