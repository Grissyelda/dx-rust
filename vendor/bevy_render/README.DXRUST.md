# bevy_render 0.19.1, modified for DX RUST

This is bevy_render 0.19.1 (MIT / Apache-2.0, see LICENSE-MIT and LICENSE-APACHE) with one change:

- `src/render_resource/pipeline_cache.rs`: a public `DRIVER_PIPELINE_CACHE` (a wgpu `PipelineCache`, set by the
  game once the render device exists) is passed as `cache` to every render and compute pipeline Bevy creates.
  Upstream always passes `None`, so the driver compiled every pipeline from scratch on every run. The game keeps
  the cache's data on disk between runs (dxview `pipecache.rs`).

Used through `[patch.crates-io]` in the workspace Cargo.toml.

- `batching/gpu_preprocessing.rs`: `DXVIEW_FORCE_CPU_PREPROCESS` forces GpuPreprocessingMode::None (the path Mali drivers older than r48 take) for testing on a desktop.
