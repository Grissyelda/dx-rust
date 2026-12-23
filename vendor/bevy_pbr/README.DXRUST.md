# bevy_pbr 0.20.1, modified for DX RUST

This is bevy_pbr 0.20.1 (MIT / Apache-2.0, see LICENSE-MIT and LICENSE-APACHE) with these changes:

- `src/lightmap/mod.rs`: entities that use the same lightmap image share one slot (`RenderLightmaps::by_image`,
  reference-counted; the slot is freed when its last user goes). Upstream gives every lightmapped entity a slot of
  its own, so a level lit from a single atlas filled one slab per four entities: a lightmap bind group per slab in
  every render phase, rebuilt every frame, and lightmapped meshes in different slabs could not share a draw.
- `src/cluster/cluster_raster.wesl` (`cull_spot_light`): the two square roots are of `max(0.0, ...)`. A cluster tile
  right on a spot light's axis could round to just under zero, and the NaN dropped the light from that tile: a black
  rectangle in the middle of a flashlight's beam.

Used through `[patch.crates-io]` in the workspace Cargo.toml.

- `material.rs`: the per-material change checks are plain loops instead of jobs for the worker pool.
- `prepass/mod.rs`: last frame's transforms are only kept while a camera has a motion vector prepass.
- `render/skin.rs`: joint matrices are uploaded only as far as skins reach, and not at all without any.
- `ssao/mod.rs`: a camera that loses its SSAO loses its render-world resources with it, so ambient occlusion can be
  switched off (and the depth prepass taken away) in play.
