//! DX RUST: bind groups made again with the very same contents are handed back instead of created anew.
//!
//! Every frame a dozen systems (mesh, view, preprocessing, clustering, UI, post passes) build their bind groups from
//! scratch, nearly always from the same buffers and textures as the frame before. Creating one validates it and
//! allocates a descriptor set; dropping last frame's frees that again. Together that was about a fifth of the render
//! thread's time in a scene of 70 draw calls. A bind group is immutable, so the same layout with the same resources
//! at the same offsets is the same bind group.

use crate::render_resource::BindGroup;
use bevy_platform::hash::FixedHasher;
use core::hash::{BuildHasher, Hash, Hasher};
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use wgpu::{BindGroupEntry, BindingResource};

/// Entries not asked for in this many frames are dropped (with the buffers and textures they hold).
const KEEP_FRAMES: u32 = 8;

#[derive(PartialEq, Eq)]
enum Bound {
    Buffer(wgpu::Buffer, u64, u64),
    Sampler(wgpu::Sampler),
    View(wgpu::TextureView),
}

struct Cached {
    layout: wgpu::BindGroupLayout,
    bound: Vec<(u32, Bound)>,
    group: BindGroup,
    used: u32,
}

#[derive(Default)]
struct Cache {
    groups: HashMap<u64, Vec<Cached>, FixedHasher>,
    frame: u32,
    /// DXVIEW_BGLOG: how often each label was made new since the last report.
    log: Option<HashMap<String, u32>>,
    hits: u64,
    misses: u64,
}

fn cache() -> &'static Mutex<Cache> {
    static CACHE: OnceLock<Mutex<Cache>> = OnceLock::new();
    CACHE.get_or_init(Default::default)
}

fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("DXVIEW_NO_BINDGROUP_CACHE").is_none())
}

/// The key's hash, or None for a bind group that isn't cached (resource arrays: long, and only rebuilt on change).
fn key(layout: &wgpu::BindGroupLayout, entries: &[BindGroupEntry]) -> Option<u64> {
    let mut h = FixedHasher.build_hasher();
    layout.hash(&mut h);
    for e in entries {
        e.binding.hash(&mut h);
        match &e.resource {
            BindingResource::Buffer(b) => (b.buffer, b.offset, b.size.map_or(0, |s| s.get())).hash(&mut h),
            BindingResource::Sampler(s) => s.hash(&mut h),
            BindingResource::TextureView(v) => v.hash(&mut h),
            _ => return None,
        }
    }
    Some(h.finish())
}

fn same(c: &Cached, layout: &wgpu::BindGroupLayout, entries: &[BindGroupEntry]) -> bool {
    c.layout == *layout
        && c.bound.len() == entries.len()
        && c.bound.iter().zip(entries).all(|((n, b), e)| {
            *n == e.binding
                && match (b, &e.resource) {
                    (Bound::Buffer(x, at, len), BindingResource::Buffer(y)) => {
                        x == y.buffer && *at == y.offset && *len == y.size.map_or(0, |s| s.get())
                    }
                    (Bound::Sampler(x), BindingResource::Sampler(y)) => x == *y,
                    (Bound::View(x), BindingResource::TextureView(y)) => x == *y,
                    _ => false,
                }
        })
}

/// The bind group made earlier with these contents, or `make`'s, remembered.
pub(super) fn get_or_create(
    label: Option<&str>,
    layout: &wgpu::BindGroupLayout,
    entries: &[BindGroupEntry],
    make: impl FnOnce() -> BindGroup,
) -> BindGroup {
    let Some(k) = enabled().then(|| key(layout, entries)).flatten() else {
        return make();
    };
    if let Ok(mut guard) = cache().lock() {
        let c = &mut *guard;
        if let Some(found) = c.groups.get_mut(&k).and_then(|v| v.iter_mut().find(|x| same(x, layout, entries))) {
            found.used = c.frame;
            c.hits += 1;
            return found.group.clone();
        }
        c.misses += 1;
        if c.log.is_some() {
            let name = label.unwrap_or("?").to_string();
            *c.log.get_or_insert_default().entry(name).or_default() += 1;
        }
    }
    let group = make();
    let bound = entries
        .iter()
        .map(|e| {
            let b = match &e.resource {
                BindingResource::Buffer(b) => {
                    Bound::Buffer(b.buffer.clone(), b.offset, b.size.map_or(0, |s| s.get()))
                }
                BindingResource::Sampler(s) => Bound::Sampler((*s).clone()),
                BindingResource::TextureView(v) => Bound::View((*v).clone()),
                _ => unreachable!("key() refused it"),
            };
            (e.binding, b)
        })
        .collect();
    if let Ok(mut c) = cache().lock() {
        let used = c.frame;
        c.groups.entry(k).or_default().push(Cached { layout: layout.clone(), bound, group: group.clone(), used });
    }
    group
}

/// Once a frame, after submitting: forget what's no longer asked for.
pub fn end_frame() {
    let Ok(mut c) = cache().lock() else { return };
    c.frame = c.frame.wrapping_add(1);
    let now = c.frame;
    if now.is_multiple_of(KEEP_FRAMES) {
        c.groups.retain(|_, v| {
            v.retain(|x| now.wrapping_sub(x.used) <= KEEP_FRAMES);
            !v.is_empty()
        });
    }
}

/// (reused, created, held now) since the last call.
pub fn take_stats() -> (u64, u64, usize) {
    let Ok(mut c) = cache().lock() else { return (0, 0, 0) };
    if let Some(l) = c.log.take() {
        let mut l: Vec<_> = l.into_iter().collect();
        l.sort_by_key(|x| core::cmp::Reverse(x.1));
        println!("BGLOG created: {l:?}");
    }
    c.log = std::env::var_os("DXVIEW_BGLOG").map(|_| HashMap::default());
    let held = c.groups.values().map(Vec::len).sum();
    (core::mem::take(&mut c.hits), core::mem::take(&mut c.misses), held)
}
