# bevy_render 0.20.1, modified for DX RUST

This is bevy_render 0.20.1 (MIT / Apache-2.0, see LICENSE-MIT and LICENSE-APACHE) with these changes:

- `src/render_resource/pipeline_cache.rs`: a public `DRIVER_PIPELINE_CACHE` (a wgpu `PipelineCache`, set by the
  game once the render device exists) is passed as `cache` to every render and compute pipeline Bevy creates.
  Upstream always passes `None`, so the driver compiled every pipeline from scratch on every run. The game keeps
  the cache's data on disk between runs (dxview `pipecache.rs`).

Used through `[patch.crates-io]` in the workspace Cargo.toml.

- `batching/gpu_preprocessing.rs`: `DXVIEW_FORCE_CPU_PREPROCESS` forces GpuPreprocessingMode::None (the path Mali drivers older than r48 take) for testing on a desktop.
- `renderer/bind_group_cache.rs` (new), `renderer/render_device.rs`: `create_bind_group` hands back the bind group made
  earlier from the same layout and resources instead of creating it again every frame (`DXVIEW_NO_BINDGROUP_CACHE` turns
  it off).
- `renderer/render_context.rs`: `share_encoders` lets render systems that run in order record into one command encoder
  (a new one every 16 passes); `finish_encoders_on` picks the thread pool that finishes them.
- `renderer/write_batch.rs` (new), `slab_allocator.rs`: `batch_writes` gathers a frame's small buffer writes and copies
  them out of one staging buffer before the next submission.
- `renderer/mod.rs`, `gpu_readback.rs`, `view/window/screenshot.rs`: no empty submission when there is no screenshot or
  readback to make.
- `renderer/frame_times.rs` (new), `renderer/mod.rs`, `view/window/mod.rs`, `pipelined_rendering.rs`: clocks for the waits
  of a frame (swapchain image, present, the main thread waiting for the render thread), for the profiler and hitch.log.
- `slab_allocator.rs`, `mesh/allocator.rs`: a mesh uploaded again at the same size is written over in place (upstream frees
  and allocates it anew, and rebuilds the whole buffer when nothing else is in it).
