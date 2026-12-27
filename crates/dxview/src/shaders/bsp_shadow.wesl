// The lit BSP with real-time shadows over its lightmap (shadowlight.rs). Otherwise Bevy's StandardMaterial
// fragment shader. Each shadow-mapped point light in the fragment's cluster is one of shadowlight's lights: its
// colour x intensity carries the Unreal light's colour (x ENCODE), its range the Unreal radius. Where its shadow
// map says the texel is blocked, the light's own term of the bake comes off the lightmap - in gamma space, as
// dx-level's bake summed it: colour x (1 - d / r) x |N.L| x LIGHT_GAIN.
//
// BSP_SPOT_SHADOWS and BSP_RELIGHT (shadowlight.rs, BspShadowKey) compile the spot-shadow walk and remastered
// lighting in only for materials that use them: the branches that guard them are uniform per material, so a material
// without them never ran them, but the shader carried their code. BSP_CLASSIC_LIGHTS (Lean Rendering) lights the
// surface with classic_lighting below instead of Bevy's apply_pbr_lighting. BSP_DETAIL samples the detail texture only
// where the surface has one and Detail Textures is on, the only places it was ever used. BSP_NO_DYNLIGHTS leaves the
// Classic lights' walk out where no dynamic light can reach (the sky room's faces), and BSP_SPOT_LIGHTS puts its spot
// cone in only with Flashlight Cone on.

import bevy_pbr::render::{
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{alpha_discard, apply_pbr_lighting, main_pass_post_lighting_processing},
    pbr_types::{PbrInput, STANDARD_MATERIAL_FLAGS_UNLIT_BIT},
    forward_io::{VertexOutput, FragmentOutput},
    mesh_view_bindings as view_bindings,
    mesh_view_types,
    clustered_forward as clustering,
};
import dxview::shadow_spots as spot_shadows;
@if(DEPTH_PREPASS && BSP_RELIGHT)
import bevy_pbr::prepass::utils as prepass_utils;
@if(DEPTH_PREPASS && BSP_RELIGHT)
import bevy_pbr::render::view_transformations::{position_world_to_clip, depth_ndc_to_view_z};
@if(BINDLESS)
import bevy_render::bindless::{bindless_textures_2d, bindless_samplers_filtering};
@if(BINDLESS)
import bevy_pbr::render::mesh_bindings::mesh;

struct BspShadowParams {
    p: vec4<f32>,
    q: vec4<f32>,
    r: vec4<f32>,
    s: vec4<f32>,
    u: vec4<f32>,
    w: vec4<f32>,
    // Lit Windows: where in the picture the panes are.
    win: vec4<f32>,
}

// Bindless (shadowlight.rs): the material's slot picks its params and textures out of shared arrays. `bsp` and the
// texture indices are set once at the top of the fragment shader.

@if(BINDLESS)
struct BspShadowIndices {
    params: u32,        // 100
    mask: u32,          // 101
    mask_sampler: u32,  // 102
    lights: u32,        // 103
    detail: u32,        // 104
    detail_sampler: u32, // 105
    fine: u32,          // 106
    fine_index: u32,    // 107
    nook: u32,          // 108
    nook_sampler: u32,  // 109
}
@if(BINDLESS)
@group(constants::MATERIAL_BIND_GROUP) @binding(110) var<storage> bsp_indices: array<BspShadowIndices>;
@if(BINDLESS)
@group(constants::MATERIAL_BIND_GROUP) @binding(111) var<storage> bsp_params: array<BspShadowParams>;
@if(BINDLESS)
var<private> bsp: BspShadowParams;
@if(BINDLESS)
var<private> bsp_ix: BspShadowIndices;

@if(BINDLESS)
fn bsp_load(instance_index: u32) {
    let slot = mesh[instance_index].material_and_lightmap_bind_group_slot & 0xffffu;
    bsp_ix = bsp_indices[slot];
    bsp = bsp_params[bsp_ix.params];
}
@if(BINDLESS)
fn mask_sample(uv: vec2<f32>) -> vec4<f32> {
    return textureSampleLevel(bindless_textures_2d[bsp_ix.mask], bindless_samplers_filtering[bsp_ix.mask_sampler], uv, 0.0);
}
@if(BINDLESS)
fn lights_load(c: vec2<i32>) -> vec4<f32> {
    return textureLoad(bindless_textures_2d[bsp_ix.lights], c, 0);
}
@if(BINDLESS)
fn detail_sample(uv: vec2<f32>) -> vec4<f32> {
    return textureSample(bindless_textures_2d[bsp_ix.detail], bindless_samplers_filtering[bsp_ix.detail_sampler], uv);
}
@if(!BINDLESS)
@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> bsp: BspShadowParams;
@if(!BINDLESS)
@group(constants::MATERIAL_BIND_GROUP) @binding(101) var relight_mask: texture_2d<f32>;
@if(!BINDLESS)
@group(constants::MATERIAL_BIND_GROUP) @binding(102) var relight_mask_sampler: sampler;
@if(!BINDLESS)
@group(constants::MATERIAL_BIND_GROUP) @binding(103) var relight_lights: texture_2d<f32>;
@if(!BINDLESS)
@group(constants::MATERIAL_BIND_GROUP) @binding(104) var detail_tex: texture_2d<f32>;
@if(!BINDLESS)
@group(constants::MATERIAL_BIND_GROUP) @binding(105) var detail_tex_sampler: sampler;

@if(BINDLESS)
fn fine_sample(uv: vec2<f32>) -> f32 {
    return textureSampleLevel(bindless_textures_2d[bsp_ix.fine], bindless_samplers_filtering[bsp_ix.mask_sampler], uv, 0.0).r;
}
@if(BINDLESS)
fn nook_sample(uv: vec2<f32>) -> f32 {
    return textureSampleLevel(bindless_textures_2d[bsp_ix.nook], bindless_samplers_filtering[bsp_ix.nook_sampler], uv, 0.0).r;
}
@if(BINDLESS)
fn fine_index_load(c: vec2<i32>) -> vec4<f32> {
    return textureLoad(bindless_textures_2d[bsp_ix.fine_index], c, 0);
}
@if(BINDLESS)
fn fine_sizes() -> array<vec2<f32>, 3> {
    return array<vec2<f32>, 3>(
        vec2<f32>(textureDimensions(bindless_textures_2d[bsp_ix.mask])),
        vec2<f32>(textureDimensions(bindless_textures_2d[bsp_ix.fine])),
        vec2<f32>(textureDimensions(bindless_textures_2d[bsp_ix.fine_index]))
    );
}
@if(!BINDLESS)
@group(constants::MATERIAL_BIND_GROUP) @binding(106) var fine_tiles: texture_2d<f32>;
@if(!BINDLESS)
@group(constants::MATERIAL_BIND_GROUP) @binding(107) var fine_index: texture_2d<f32>;
@if(!BINDLESS)
@group(constants::MATERIAL_BIND_GROUP) @binding(108) var nook_tex: texture_2d<f32>;
@if(!BINDLESS)
@group(constants::MATERIAL_BIND_GROUP) @binding(109) var nook_sampler: sampler;
@if(!BINDLESS)
fn nook_sample(uv: vec2<f32>) -> f32 {
    return textureSampleLevel(nook_tex, nook_sampler, uv, 0.0).r;
}
@if(!BINDLESS)
fn fine_sample(uv: vec2<f32>) -> f32 {
    return textureSampleLevel(fine_tiles, relight_mask_sampler, uv, 0.0).r;
}
@if(!BINDLESS)
fn fine_index_load(c: vec2<i32>) -> vec4<f32> {
    return textureLoad(fine_index, c, 0);
}
@if(!BINDLESS)
fn fine_sizes() -> array<vec2<f32>, 3> {
    return array<vec2<f32>, 3>(
        vec2<f32>(textureDimensions(relight_mask)),
        vec2<f32>(textureDimensions(fine_tiles)),
        vec2<f32>(textureDimensions(fine_index))
    );
}

@if(!BINDLESS)
fn bsp_load(instance_index: u32) {}
@if(!BINDLESS)
fn mask_sample(uv: vec2<f32>) -> vec4<f32> {
    return textureSampleLevel(relight_mask, relight_mask_sampler, uv, 0.0);
}
@if(!BINDLESS)
fn lights_load(c: vec2<i32>) -> vec4<f32> {
    return textureLoad(relight_lights, c, 0);
}
@if(!BINDLESS)
fn detail_sample(uv: vec2<f32>) -> vec4<f32> {
    return textureSample(detail_tex, detail_tex_sampler, uv);
}

// How much of each of the surface's three lights reaches this spot: the bake's mask, or where a shadow's edge runs
// through its block, Fine Shadows' tile (dx_level::fine: blocks of 8 texels, tiles of 34 with one all round, 240 a row).
fn reach_at(uv: vec2<f32>, was: vec4<f32>) -> vec4<f32> {
    let size = fine_sizes();
    if (size[2].x < 1.5) {
        return was;
    }
    let px = uv * size[0];
    let block = floor(px / 8.0);
    let ids = fine_index_load(vec2<i32>(block));
    var now = was;
    let at = 1.0 + (px - block * 8.0) * 4.0;
    for (var c: u32 = 0u; c < 3u; c = c + 1u) {
        if (ids[c] > 0.5) {
            let t = ids[c] - 1.0;
            let row = floor(t / 240.0 + 0.0001);
            now[c] = fine_sample((vec2<f32>(t - row * 240.0, row) * 34.0 + at) / size[1]);
        }
    }
    return now;
}

// Wet Ground (wetness.rs): how rain has changed this spot. The relit highlights read `wet_rough` / `wet_shine`.
var<private> wet_rough: f32;
var<private> wet_shine: f32;

fn wet_hash(c: vec2<f32>) -> f32 {
    let q = fract(vec3<f32>(c.xyx) * vec3<f32>(0.1031, 0.1030, 0.0973));
    let r = q + dot(q, q.yzx + 33.33);
    return fract((r.x + r.y) * r.z);
}
fn wet_noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    return mix(mix(wet_hash(i), wet_hash(i + vec2<f32>(1.0, 0.0)), u.x), mix(wet_hash(i + vec2<f32>(0.0, 1.0)), wet_hash(i + vec2<f32>(1.0, 1.0)), u.x), u.y);
}

// Rings where drops fall into standing water (its slope).
fn wet_rings(p: vec2<f32>, t: f32, rain: f32) -> vec2<f32> {
    var g = vec2<f32>(0.0);
    let base = floor(p / 0.32);
    for (var k = 0; k < 4; k++) {
        let c = base + vec2<f32>(f32(k & 1), f32(k >> 1)) - step(fract(p / 0.32), vec2<f32>(0.5));
        let h = wet_hash(c);
        if (h > rain) {
            continue;
        }
        let age = fract(t / (0.7 + h) + h * 7.0);
        let v = p - (c + 0.3 + 0.4 * vec2<f32>(wet_hash(c + 3.1), wet_hash(c + 7.7))) * 0.32;
        let d = length(v);
        let x = (d - age * 0.13) * 90.0;
        g += v / max(d, 1e-3) * sin(x) * exp(-x * x * 0.18) * (1.0 - age);
    }
    return g * 0.10;
}

struct Wet {
    // What's left of the surface's own brightness, and how much water stands on it.
    dark: f32,
    puddle: f32,
    slope: vec2<f32>,
    // Reflections are on (ssr.rs): the pools mirror what's on screen.
    mirrors: f32,
    // The thin film of water on top (0..1).
    film: f32,
}

fn wet_ground(wp: vec3<f32>, n: vec3<f32>, soak: f32, open: f32, base: vec3<f32>, t: f32) -> Wet {
    var out: Wet;
    out.dark = 1.0;
    out.puddle = 0.0;
    out.slope = vec2<f32>(0.0);
    let sky = lights_load(vec2<i32>(0, 1));
    out.mirrors = sky.w;
    out.film = 0.0;
    let wet = sky.x * open;
    if (wet < 0.01 || soak < 0.1) {
        return out;
    }
    let up = smoothstep(0.55, 0.95, n.y);
    let broad = wet_noise(wp.xz * 0.35);
    let small = wet_noise(wp.xz * 1.4 + 17.3);
    // Walls take the rain in runs down from their tops, and less of it.
    let along = dot(wp.xz, vec2<f32>(-n.z, n.x));
    let runs = 0.25 + 0.75 * wet_noise(vec2<f32>(along * 2.2, wp.y * 0.22));
    let taken = wet * mix(runs * 0.55, 0.78 + 0.22 * small, up);
    // Pores fill and swallow light; paint and metal only shine.
    let pores = select(select(0.7, 0.25, soak > 0.45), 1.0, soak > 0.8);
    out.dark = 1.0 - 0.36 * pores * taken;
    if (soak > 0.45) {
        wet_rough = mix(wet_rough, min(wet_rough, 0.38), taken * 0.85);
        wet_shine = wet_shine + 0.28 * taken;
        out.film = taken * up;
    }
    // Standing water: a few shallow pools on level ground, first in the darker, lower bits of the picture.
    if (soak > 0.45 && n.y > 0.985) {
        let deep = broad * 0.66 + small * 0.34 - (dot(base, vec3<f32>(0.3, 0.6, 0.1)) - 0.12) * 0.35;
        let edge = mix(1.02, 0.69, wet * wet);
        out.puddle = smoothstep(edge, edge + 0.07, deep) * smoothstep(0.6, 1.0, open);
        if (out.puddle > 0.0) {
            out.dark *= mix(1.0, 0.5, out.puddle);
            wet_rough = mix(wet_rough, 0.13, out.puddle);
            wet_shine = mix(wet_shine, 0.75, out.puddle);
            if (sky.y > 0.05) {
                out.slope = wet_rings(wp.xz, t, sky.y * 0.8) * out.puddle;
            }
        }
    }
    return out;
}

// Weathered Surfaces (relight.rs `wear`): dirt where it gathers, uneven tone over long walls, and the material's own
// grain up close. What's left of the surface's colour.
fn weathered(wp: vec3<f32>, n: vec3<f32>, tucked: f32, open: f32, dirt: f32, grain: f32) -> vec3<f32> {
    let level_face = abs(n.y) > 0.7;
    let p = select(vec2<f32>(dot(wp.xz, vec2<f32>(-n.z, n.x)), wp.y), wp.xz, level_face);
    // Long walls and floors: a little darker here, a little lighter there.
    let tone = wet_noise(p * 0.45 + 5.1) * 0.6 + wet_noise(p * 1.7) * 0.4;
    // Dirt: in blotches on the ground, drawn out downward on walls.
    let blotch = select(wet_noise(vec2<f32>(p.x * 3.1, p.y * 0.7)), wet_noise(p * 2.3 + 40.0), level_face) * 0.6 + wet_noise(p * 7.0 + 9.0) * 0.4;
    let much = dirt * mix(0.4, 1.0, open);
    let grime = smoothstep(0.28, 0.95, tucked * 1.5 + (blotch - 0.5) * 0.55) * much;
    var c = mix(vec3<f32>(1.0), vec3<f32>(0.42, 0.39, 0.34), grime);
    c *= 1.0 + (tone - 0.5) * 0.34 * much;
    // Grain, as fine as the pixels can show.
    if (grain > 0.0) {
        let foot = max(length(fwidth(wp)), 1e-5);
        let near_a = 1.0 - smoothstep(0.25, 0.7, foot * 70.0);
        let near_b = 1.0 - smoothstep(0.25, 0.7, foot * 210.0);
        if (near_a > 0.0) {
            var g = (wet_noise(p * 70.0) - 0.5) * 0.32 * near_a;
            if (near_b > 0.0) {
                g += (wet_noise(p * 210.0 + 3.7) - 0.5) * 0.34 * near_b;
            }
            c *= 1.0 + g * grain;
        }
    }
    return c;
}

// Lit Windows (dx_level::windows): the same arithmetic as its `hash`.
fn window_hash(c: vec2<i32>, seed: u32) -> u32 {
    var h = (bitcast<u32>(c.x) * 73856093u) ^ (bitcast<u32>(c.y) * 19349663u) ^ (seed * 83492791u);
    h = h * 747796405u + 2891336453u;
    let w = ((h >> ((h >> 28u) + 4u)) ^ h) * 277803737u;
    return (w >> 22u) ^ w;
}

// What a lit window gives off at this spot, and how much of the wall's own look that replaces: the room behind the glass (a box lit from its ceiling, seen at the angle
// you look in), a curtain or blind before it, now and then only a television; or the light through painted curtains.
fn window_light(uv: vec2<f32>, wp: vec3<f32>, n: vec3<f32>, base: vec3<f32>, seed: u32, t: f32) -> vec4<f32> {
    // How far a whole picture reaches across and down the wall, in metres.
    let dp1 = dpdx(wp);
    let dp2 = dpdy(wp);
    let du1 = dpdx(uv);
    let du2 = dpdy(uv);
    let cell = floor(uv);
    let f = uv - cell;
    let rect = bsp.win;
    if (any(f < rect.xy) || any(f > rect.zw)) {
        return vec4<f32>(0.0);
    }
    let h = window_hash(vec2<i32>(cell), seed);
    if (h % 6u != 0u) {
        return vec4<f32>(0.0);
    }
    let what = (h >> 8u) & 255u;
    let tv = what < 26u;
    let vary = f32((h >> 16u) & 255u) / 255.0;
    // Old bulbs and tubes: mostly warm, each a little different.
    var lamp = mix(vec3<f32>(1.0, 0.56, 0.23), vec3<f32>(1.0, 0.76, 0.46), vary) * (0.65 + 0.35 * f32((h >> 24u) & 255u) / 255.0);
    if (tv) {
        let beat = floor(t * (1.3 + vary));
        let cut = wet_hash(vec2<f32>(beat, f32(seed) + vary * 97.0));
        let shimmer = wet_noise(vec2<f32>(t * 5.0, vary * 50.0));
        lamp = mix(vec3<f32>(0.30, 0.45, 0.85), vec3<f32>(0.55, 0.55, 0.65), cut) * (0.18 + 0.30 * cut + 0.10 * shimmer);
    }
    if (bsp.w.z > 1.5) {
        // Painted curtains, lit from behind: brighter in the middle, dim where the frame is.
        let c = (f - rect.xy) / (rect.zw - rect.xy) - 0.5;
        let lum = dot(base, vec3<f32>(0.3, 0.6, 0.1));
        let cloth = smoothstep(0.015, 0.10, lum);
        return vec4<f32>(lamp * min(0.10 + lum * 0.75, 0.40) * cloth * (1.0 - 0.9 * dot(c, c)), cloth * 0.8);
    }
    let glass = 1.0 - smoothstep(bsp.w.w * 0.6, bsp.w.w * 1.5, max(base.r, max(base.g, base.b)));
    if (glass < 0.01) {
        return vec4<f32>(0.0);
    }
    let det = du1.x * du2.y - du2.x * du1.y;
    if (abs(det) < 1e-12) {
        return vec4<f32>(lamp * 0.15 * glass, glass);
    }
    let across = (dp1 * du2.y - dp2 * du1.y) / det;
    let down = (dp2 * du1.x - dp1 * du2.x) / det;
    let span = rect.zw - rect.xy;
    var p = (f - rect.xy) / span;
    let look = normalize(wp - view_bindings::view.world_position.xyz);
    // Pane widths and heights per metre of looking in; `p.y` runs from the top of the window down.
    var d = vec2<f32>(dot(look, across) / max(dot(across, across), 1e-6), dot(look, down) / max(dot(down, down), 1e-6)) / span;
    if (down.y > 0.0) {
        p.y = 1.0 - p.y;
        d.y = -d.y;
    }
    let into = max(dot(look, -n), 0.03);
    let foot = length(fwidth(p));
    // The room: wider than the window, its ceiling a little above, its floor below the sill.
    let deep = 2.6 + 1.6 * vary;
    let tz = deep / into;
    let tx = (select(-0.45, 1.45, d.x > 0.0) - p.x) / select(d.x, select(-1e-4, 1e-4, d.x > 0.0), abs(d.x) < 1e-4);
    let ty = (select(-0.22, 1.7, d.y > 0.0) - p.y) / select(d.y, select(-1e-4, 1e-4, d.y > 0.0), abs(d.y) < 1e-4);
    let far = min(tz, min(tx, ty));
    let hit = vec3<f32>(p + d * far, into * far);
    var paint = vec3<f32>(0.62, 0.55, 0.44);
    if (far == ty) {
        paint = select(vec3<f32>(0.80, 0.78, 0.72), vec3<f32>(0.24, 0.16, 0.10), d.y > 0.0);
    } else if (far == tz) {
        // Something stands or hangs against the back wall.
        let a = f32((h >> 12u) & 15u) / 15.0;
        if (hit.y > 0.62 && abs(hit.x - a) < 0.33) {
            paint *= 0.35;
        } else if (hit.y > 0.12 && hit.y < 0.42 && abs(hit.x - 1.0 + a) < 0.16) {
            paint *= 0.55;
        }
    }
    let from_lamp = length(vec3<f32>((hit.xy - vec2<f32>(0.5, -0.1)) * vec2<f32>(1.3, 1.5), hit.z - deep * 0.55));
    var c = paint * lamp * 0.95 / (0.7 + 0.45 * from_lamp * from_lamp);
    // Net curtains to the sides, a blind let part of the way down, or nothing.
    if (what > 150u) {
        let open = 0.10 + 0.24 * vary;
        let fold = 0.78 + 0.22 * cos(p.x * 62.0 + vary * 9.0) * (1.0 - smoothstep(0.02, 0.05, foot));
        let cloth = lamp * vec3<f32>(0.40, 0.34, 0.27) * fold * (1.0 - 0.35 * p.y);
        c = mix(c, cloth, smoothstep(open, open + 0.03, abs(p.x - 0.5)));
    } else if (what > 96u) {
        let to = 0.35 + 0.65 * vary;
        let slat = mix(0.5, smoothstep(0.55, 0.80, fract(p.y * 17.0)), 1.0 - smoothstep(0.015, 0.035, foot));
        let blind = lamp * mix(vec3<f32>(0.13, 0.11, 0.085), vec3<f32>(0.42, 0.37, 0.28), slat);
        c = mix(blind, c, smoothstep(to, to + 0.02, p.y));
    }
    return vec4<f32>(c * glass * 0.52, glass * 0.8);
}

// Remastered lighting (relight.rs): the lightmap relit per pixel by the surface's three strongest lights (their ids
// ride in the vertex colour, their reach per texel in the mask atlas, both from dx-level's bake). Each light's baked
// term - colour x (1 - d/r) x |N.L| over the flat face - is swapped for the same term over the normal-mapped
// face, so bricks and planks catch the light while every shadow of the bake stays; a highlight per light by the
// material's roughness comes on top. Returns (relit lightmap, highlight).
struct Relit {
    light: vec3<f32>,
    spec: vec3<f32>,
}

fn ggx(ndh: f32, rough: f32) -> f32 {
    let a = max(rough * rough, 0.02);
    let a2 = a * a;
    let d = ndh * ndh * (a2 - 1.0) + 1.0;
    return a2 / (3.14159 * d * d);
}

// Contact shadows: a short walk from the surface toward a lamp through the picture's depth. Whatever stands in the way
// within a foot and a half - a shoe, a step's edge, a pipe on the wall (not the vertex-animated props: they aren't in the depth picture) - puts its foot in shadow, which the
// lightmap knows nothing of. 1 = in the light.
@if(DEPTH_PREPASS && BSP_RELIGHT)
fn contact(wp: vec3<f32>, n: vec3<f32>, l: vec3<f32>, d: f32, frag: vec2<f32>, dist: f32) -> f32 {
    let far = min(0.42, d * 0.7);
    // (Off the surface by more the further away it is: a depth texel covers more there.)
    let start = wp + n * (0.008 + 0.0028 * dist);
    let j = fract(52.9829189 * fract(dot(floor(frag), vec2<f32>(0.06711056, 0.00583715))));
    var dark = 0.0;
    for (var i = 0; i < 10; i++) {
        let k = (f32(i) + 0.35 + 0.65 * j) / 10.0;
        // (Closer steps near the surface.)
        let p = start + l * far * k * mix(0.45, 1.0, k);
        let c = position_world_to_clip(p);
        if (c.w <= 0.01) {
            break;
        }
        let uv = vec2<f32>(c.x / c.w * 0.5 + 0.5, 0.5 - c.y / c.w * 0.5);
        if (any(uv <= vec2<f32>(0.0)) || any(uv >= vec2<f32>(1.0))) {
            break;
        }
        let px = view_bindings::view.viewport.xy + uv * view_bindings::view.viewport.zw;
        let scene = prepass_utils::prepass_depth(vec4<f32>(px, 0.0, 0.0), 0u);
        if (scene <= 0.0) {
            continue;
        }
        // How far in front of the ray the picture is there: behind something thicker than this nothing is known.
        let gap = depth_ndc_to_view_z(scene) - depth_ndc_to_view_z(c.z / c.w);
        if (gap > 0.012 + 0.004 * dist && gap < 0.34) {
            dark = max(dark, 1.0 - 0.75 * k);
        }
    }
    return 1.0 - 0.8 * dark * (1.0 - smoothstep(9.0, 14.0, dist));
}

fn relight(frag: vec4<f32>, lm: vec3<f32>, wp: vec3<f32>, flat_n: vec3<f32>, mapped_n: vec3<f32>, ids: vec4<f32>, uv_b: vec2<f32>, v: vec3<f32>) -> Relit {
    var s = to_srgb(lm);
    var spec = vec3<f32>(0.0);
    let was = mask_sample(uv_b);
    let vis = reach_at(uv_b, was);
    let gain = bsp.p.z;
    let dist = distance(wp, view_bindings::view.world_position.xyz);
    let touch = dist < 14.0 && lights_load(vec2<i32>(0, 1)).z > 0.5;
    for (var c: u32 = 0u; c < 3u; c = c + 1u) {
        let idf = ids[c];
        if (idf < 0.75) {
            continue;
        }
        let id = i32(round(idf) - 1.0);
        let lp = lights_load(vec2<i32>(id * 2, 0));
        let lc = lights_load(vec2<i32>(id * 2 + 1, 0)).rgb;
        let to = lp.xyz - wp;
        let d = length(to);
        if (d >= lp.w || d < 1e-4) {
            continue;
        }
        let l = to / d;
        let near = 1.0 - d / lp.w;
        let reach = near * vis[c];
        let fd = dot(flat_n, l);
        // The bake lit both sides of a face (|N.L|): lit from behind, mirror the mapped normal through the face.
        var m = mapped_n;
        if (fd < 0.0) {
            m = m - 2.0 * dot(m, flat_n) * flat_n;
        }
        let mapped = max(dot(m, l * sign(fd + 1e-6)), 0.0);
        // (The lightmap holds this light with the mask's own, coarser shadow: that comes out.)
        var lit = mapped;
        @if(DEPTH_PREPASS && BSP_RELIGHT)
        if (touch && fd > 0.05 && reach * max(lc.r, max(lc.g, lc.b)) * gain > 0.04) {
            lit = mapped * contact(wp, flat_n, l, d, frag.xy, dist);
        }
        s = s + lc * near * (vis[c] * lit - was[c] * abs(fd)) * gain;
        // Highlight: GGX with a Schlick Fresnel (metal tints it by... the caller), energy kept modest.
        let h = normalize(l * sign(fd + 1e-6) + v);
        let ndh = max(dot(m, h), 0.0);
        let f = 0.04 + 0.96 * pow(1.0 - max(dot(h, v), 0.0), 5.0);
        // (The peak is capped: a mirror-smooth surface (glass, r 0.08) peaked at ~800 and blew out under bloom.)
        spec = spec + lc * reach * lit * min(ggx(ndh, wet_rough), 12.0) * f * gain * 0.25;
    }
    s = max(s, vec3<f32>(0.0)) * bsp.s.x + vec3<f32>(bsp.s.y);
    var out: Relit;
    out.light = from_srgb(s);
    out.spec = min(spec, vec3<f32>(1.2));
    return out;
}

fn to_srgb(c: vec3<f32>) -> vec3<f32> {
    let lo = c * 12.92;
    let hi = 1.055 * pow(max(c, vec3<f32>(0.0)), vec3<f32>(1.0 / 2.4)) - 0.055;
    return select(hi, lo, c <= vec3<f32>(0.0031308));
}

fn from_srgb(c: vec3<f32>) -> vec3<f32> {
    let lo = c / 12.92;
    let hi = pow(max((c + 0.055) / 1.055, vec3<f32>(0.0)), vec3<f32>(2.4));
    return select(hi, lo, c <= vec3<f32>(0.04045));
}

// Lean Rendering's Classic lights (shadowlight.rs, classic_lights): the lit surface as Unreal 1 drew it, in place of
// Bevy's apply_pbr_lighting, whose loop over the dynamic lights held this shader at 96 registers. The lightmap carries
// the level's own lights; each dynamic light (dynlight.rs, marked by its Unreal brightness, negated, in the depth bias)
// is added to it as dx-level's bake added the static ones: colour x brightness x (1 - d / r) x N.L x LIGHT_GAIN, in the
// bake's gamma space, diffuse only. Unmarked lights (shadowlight's, Light Shafts') skip a lightmapped surface's diffuse
// in Bevy's lighting too, so they add nothing here. Directional lights (lightning) add their diffuse in Bevy's units.
// Where no light reaches, this is apply_pbr_lighting's lightmapped surface: exposure x lightmap x diffuse + emissive.
// The walk over the cluster's lights is compiled in only where a dynamic light can reach (not the sky room's faces:
// BspShadowKey), and its spot cone only with Flashlight Cone on (BSP_SPOT_LIGHTS); the surface's colour is worked out
// after it, so the walk holds fewer values live.
@if(BSP_CLASSIC_LIGHTS)
fn classic_lighting(in: PbrInput) -> vec4<f32> {
    let base = in.material.base_color;
    @if(!BSP_NO_DYNLIGHTS)
    let view_z = dot(vec4<f32>(
        view_bindings::view.view_from_world[0].z,
        view_bindings::view.view_from_world[1].z,
        view_bindings::view.view_from_world[2].z,
        view_bindings::view.view_from_world[3].z
    ), in.world_position);
    @if(!BSP_NO_DYNLIGHTS)
    let cluster_index = clustering::view_fragment_cluster_index(in.frag_coord.xy, view_z, in.is_orthographic);
    @if(!BSP_NO_DYNLIGHTS)
    let ranges = clustering::unpack_clusterable_object_index_ranges(cluster_index);
    var added = vec3<f32>(0.0);
    @if(!BSP_NO_DYNLIGHTS)
    for (var i: u32 = ranges.first_point_light_index_offset;
            i < ranges.first_reflection_probe_index_offset;
            i = i + 1u) {
        let light = &view_bindings::clustered_lights.data[clustering::get_clusterable_object_id(i)];
        let brightness = -(*light).shadow_depth_bias;
        if (brightness <= 0.0 ||
            ((*light).flags & mesh_view_types::POINT_LIGHT_FLAGS_AFFECTS_LIGHTMAPPED_MESH_DIFFUSE_BIT) == 0u) {
            continue;
        }
        let to = (*light).position_radius.xyz - in.world_position.xyz;
        let d = length(to);
        let r = (*light).range;
        if (d >= r || d < 1e-4) {
            continue;
        }
        let l = to / d;
        var reach = (1.0 - d / r) * max(dot(in.N, l), 0.0);
        @if(BSP_SPOT_LIGHTS)
        if (((*light).flags & mesh_view_types::POINT_LIGHT_FLAGS_SPOT_LIGHT_BIT) != 0u) {
            // Bevy's cone (spot_light in pbr_lighting.wesl): the flashlight's, with Flashlight Cone on.
            var spot_dir = vec3<f32>((*light).light_custom_data.x, 0.0, (*light).light_custom_data.y);
            spot_dir.y = sqrt(max(0.0, 1.0 - spot_dir.x * spot_dir.x - spot_dir.z * spot_dir.z));
            if (((*light).flags & mesh_view_types::POINT_LIGHT_FLAGS_SPOT_LIGHT_Y_NEGATIVE) != 0u) {
                spot_dir.y = -spot_dir.y;
            }
            let cone = saturate(dot(-l, spot_dir) * (*light).light_custom_data.z + (*light).light_custom_data.w);
            reach = reach * cone * cone;
        }
        // The colour: Bevy's colour x intensity scaled to its brightest channel (hsv_white's 1), back in gamma space.
        let rgb = (*light).color_inverse_square_range.rgb;
        // Each light's term is made linear on its own and the terms added to the lightmap's light (ours): summed in
        // gamma as the bake sums its lights, a room of overlapping lamps (The Nameless Mod's TriggerLights) went
        // white, far past what Bevy's lights give the same lamps without Lean Rendering.
        added += from_srgb(to_srgb(rgb / max(max(rgb.r, rgb.g), max(rgb.b, 1e-8))) * (brightness * reach * bsp.p.z));
    }
    var lm = in.lightmap_light + added;
    let diffuse_color = base.rgb * (1.0 - in.material.metallic) * (1.0 - in.material.specular_transmission) *
        (1.0 - in.material.diffuse_transmission);
    var direct = vec3<f32>(0.0);
    for (var i: u32 = 0u; i < view_bindings::lights.n_directional_lights; i = i + 1u) {
        let dl = &view_bindings::lights.directional_lights[i];
        if (((*dl).flags & mesh_view_types::DIRECTIONAL_LIGHT_FLAGS_AFFECTS_LIGHTMAPPED_MESH_DIFFUSE_BIT) != 0u) {
            direct += diffuse_color * (*dl).color.rgb * (max(dot(in.N, (*dl).direction_to_light), 0.0) / 3.14159265);
        }
    }
    let emissive_light = in.material.emissive.rgb * base.a *
        mix(1.0, view_bindings::view.exposure, in.material.emissive.a);
    return vec4<f32>(view_bindings::view.exposure * (direct + lm * diffuse_color) + emissive_light, base.a);
}

// The surface's own share of one shadow light at this texel, as the bake had it: when the light is one of the
// surface's three strongest (remastered lighting's ids, in the vertex colour) the bake's per-texel reach of it -
// 0 where the map's own geometry already shadowed it, so a guard's shadow never darkens a wall twice.
fn baked_reach(lp: vec3<f32>, ids: vec4<f32>, uv_b: vec2<f32>) -> f32 {
    var vis = vec4<f32>(-1.0);
    for (var c: u32 = 0u; c < 3u; c = c + 1u) {
        let idf = ids[c];
        if (idf < 0.75) {
            continue;
        }
        let id = i32(round(idf) - 1.0);
        let tp = lights_load(vec2<i32>(id * 2, 0));
        if (distance(tp.xyz, lp) < 0.05) {
            if (vis.x < -0.5) {
                vis = reach_at(uv_b, mask_sample(uv_b));
            }
            return vis[c];
        }
    }
    return -1.0;
}

fn shadowed_lightmap(lm: vec3<f32>, world_position: vec4<f32>, n: vec3<f32>, frag_coord: vec4<f32>, ortho: bool, ids: vec4<f32>, uv_b: vec2<f32>, has_ids: bool) -> vec3<f32> {
    let count = spot_shadows::gather(world_position, frag_coord, ortho);
    let s = to_srgb(lm);
    var removed = vec3<f32>(0.0);
    var total = vec3<f32>(0.0);
    var dbg_own = vec3<f32>(0.0);
    for (var i: u32 = 0u; i < count; i = i + 1u) {
        let sp = spot_shadows::spots[i];
        let to = sp.pos - world_position.xyz;
        let d = length(to);
        var own = sp.colour * (1.0 - d / sp.range) * abs(dot(to / d, n)) * bsp.p.z;
        // Only take away light the bake actually had: its reach of this light here, when it knows it...
        var gate = -1.0;
        if (has_ids) {
            gate = baked_reach(sp.pos, ids, uv_b);
        }
        if (gate >= 0.0) {
            own = own * gate;
        } else if (max(s.r, max(s.g, s.b)) < 0.6 * max(own.r, max(own.g, own.b)) && bsp.p.w < 1.5) {
            // ...else a texel the lightmap shows dark for this light (a wall between them) has nothing to lose.
            continue;
        }
        // (Too little to see, or none: walls between, a face edge-on to the lamp.)
        if (max(own.r, max(own.g, own.b)) < 0.002) {
            continue;
        }
        total += own;
        removed += own * (1.0 - spot_shadows::shadow_of(i, world_position, n, frag_coord));
        if (bsp.p.w > 1.5) {
            dbg_own = max(dbg_own, own);
        }
    }
    // DXVIEW_SHADOW_DEBUG=1: the lightmap as the bake summed it (gamma); 2: the shadow lights' own terms in red
    // over it in green.
    if (bsp.p.w > 1.5) {
        return vec3<f32>(max(dbg_own.r, max(dbg_own.g, dbg_own.b)), max(s.r, max(s.g, s.b)), 0.0);
    }
    if (bsp.p.w > 0.5) {
        return s;
    }
    if (max(removed.r, max(removed.g, removed.b)) <= 0.0) {
        return lm;
    }
    // Each light's share of what the texel really holds: where the lights' terms add up to more than the lightmap
    // (lights the bake clipped, overlapping pools), they're scaled down to it, so a shadow is never darker than
    // the light it blocks.
    let share = min(vec3<f32>(1.0), s / max(total, vec3<f32>(1e-4)));
    removed = removed * share;
    // Never quite black: what's left of the texel stands in for light bounced about.
    let left = max(s - removed * bsp.p.x, s * (1.0 - bsp.p.x));
    return from_srgb(left);
}

// Caustics: two drifting, domain-warped wave patterns whose crests meet in thin bright lines (0 .. ~1).
fn caustic_layer(p: vec2<f32>, t: f32) -> f32 {
    let w = vec2<f32>(sin(p.y * 1.3 + t * 0.7), cos(p.x * 1.1 - t * 0.6)) * 0.7;
    let q = p + w;
    let a = sin(q.x * 2.2 + t * 0.9) + sin(q.y * 2.0 - t * 1.1) + sin((q.x - q.y) * 1.5 + t * 0.6);
    // The band where the three waves agree: narrow, so the lines stay thin.
    return pow(clamp(1.0 - abs(a - 1.6) / 1.4, 0.0, 1.0), 6.0);
}

fn caustics(p: vec2<f32>, t: f32) -> f32 {
    return caustic_layer(p * 1.7, t) * 0.65 + caustic_layer(p * 2.9 + vec2<f32>(3.1, 7.3), t * 1.3) * 0.45;
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    bsp_load(in.instance_index);
    // Panning textures (PF_AutoUPan / VPan) on the GPU's clock.
    var vin = in;
    @if(VERTEX_UVS_A)
    vin.uv = in.uv + fract(bsp.u.xy * view_bindings::globals.time);
    var pbr_input = pbr_input_from_standard_material(vin, is_front);
    // The vertex colour carries remastered lighting's light ids, not a tint: StandardMaterial multiplied the
    // colour by it, so divide it back out (the ids are never 0).
    @if(VERTEX_COLORS)
    pbr_input.material.base_color = pbr_input.material.base_color / max(in.color, vec4<f32>(0.25));
    // The normal-mapped normal (relief maps), kept for remastered lighting before...
    var mapped_n = normalize(pbr_input.N);
    // ...the face's own normal, not the normal prepass's (Bevy loads that when MSAA is off; a texel the prepass
    // didn't cover would light the face from the wrong side).
    pbr_input.N = normalize(pbr_input.world_normal);
    pbr_input.material.base_color = alpha_discard(pbr_input.material.flags, pbr_input.material.alpha_cutoff, pbr_input.material.base_color);
    // Detail textures (the original renderers' DetailTexture pass): within 380 units the surface is modulated by
    // its detail picture (grey = no change, at half contrast), fading out by 760 units. q.y = the detail's UV scale;
    // compiled in only where it's above 0 with Detail Textures on (q.z), BspShadowKey.
    @if(VERTEX_UVS_A && BSP_DETAIL)
    let detail = detail_sample(vin.uv * bsp.q.y);
    @if(VERTEX_UVS_A && BSP_DETAIL)
    let units = length(view_bindings::view.world_position.xyz - pbr_input.world_position.xyz) * 52.5;
    @if(VERTEX_UVS_A && BSP_DETAIL)
    let a = clamp(2.0 - units / 380.0, 0.0, 1.0);
    @if(VERTEX_UVS_A && BSP_DETAIL)
    let d = (detail.rgb - 0.5) * 0.5 + 1.0;
    @if(VERTEX_UVS_A && BSP_DETAIL)
    pbr_input.material.base_color = vec4<f32>(pbr_input.material.base_color.rgb * mix(vec3<f32>(1.0), d, a), pbr_input.material.base_color.a);
    var puddle = 0.0;
    var pool_mirrors = 0.0;
    var film = 0.0;
    var film_mirrors = 0.0;
    wet_rough = bsp.r.z;
    wet_shine = bsp.r.y;
    @if(LIGHTMAP && VERTEX_COLORS && BSP_RELIGHT)
    if (bsp.w.x > 0.0 && (in.color.x > 0.75 || pbr_input.lightmap_light.g < 0.98)) {
        let worn = weathered(pbr_input.world_position.xyz, pbr_input.world_normal, nook_sample(in.uv_b), mask_sample(in.uv_b).a, bsp.w.x, bsp.w.y);
        pbr_input.material.base_color = vec4<f32>(pbr_input.material.base_color.rgb * worn, pbr_input.material.base_color.a);
    }
    @if(LIGHTMAP && VERTEX_COLORS && BSP_RELIGHT && BSP_WETS)
    if (bsp.r.x > 1.05) {
        let w = wet_ground(pbr_input.world_position.xyz, pbr_input.world_normal, bsp.r.x - 1.0, mask_sample(in.uv_b).a, pbr_input.material.base_color.rgb, view_bindings::globals.time);
        puddle = w.puddle;
        film = w.film;
        film_mirrors = w.film * w.mirrors * step(0.99, pbr_input.material.base_color.a);
        pool_mirrors = w.puddle * w.mirrors * step(0.99, pbr_input.material.base_color.a);
        pbr_input.material.base_color = vec4<f32>(pbr_input.material.base_color.rgb * w.dark, pbr_input.material.base_color.a);
        if (w.dark < 0.999) {
            pbr_input.material.perceptual_roughness = min(pbr_input.material.perceptual_roughness, max(wet_rough, 0.38));
        }
        if (puddle > 0.0) {
            mapped_n = normalize(mix(mapped_n, pbr_input.world_normal + vec3<f32>(w.slope.x, 0.0, w.slope.y), puddle));
        }
    }
    @if(BSP_RELIGHT)
    var spec = vec3<f32>(0.0);
    @if(BSP_RELIGHT)
    var unlit_glow = 0.0;
    @if(LIGHTMAP && BSP_SPOT_SHADOWS)
    if (bsp.p.x > 0.0) {
        var ids = vec4<f32>(0.0);
        var has_ids = false;
        @if(VERTEX_COLORS)
        ids = in.color;
        @if(VERTEX_COLORS)
        has_ids = true;
        pbr_input.lightmap_light = shadowed_lightmap(
            pbr_input.lightmap_light,
            pbr_input.world_position,
            pbr_input.world_normal,
            pbr_input.frag_coord,
            pbr_input.is_orthographic,
            ids,
            in.uv_b,
            has_ids,
        );
    }
    @if(LIGHTMAP && VERTEX_COLORS && BSP_RELIGHT)
    if (bsp.r.x > 0.5) {
        // Surfaces drawn full bright (PF_Unlit: lamps, screens, signs) have a white lightmap: they glow instead.
        // (Only faces the bake gave no lights: a face lit brightly enough to saturate its lightmap - Gunther's cell
        // window under the cell's lamps - isn't a lamp, and glowing it blew out to a white sheet under bloom.)
        if (min(pbr_input.lightmap_light.r, min(pbr_input.lightmap_light.g, pbr_input.lightmap_light.b)) > 0.98 && in.color.x < 0.75) {
            unlit_glow = bsp.s.w;
        } else {
            let v = normalize(view_bindings::view.world_position.xyz - pbr_input.world_position.xyz);
            let r = relight(in.position, pbr_input.lightmap_light, pbr_input.world_position.xyz, pbr_input.world_normal, mapped_n, in.color, in.uv_b, v);
            pbr_input.lightmap_light = r.light;
            spec = r.spec * wet_shine;
        }
    }
    // Modern Water's caustics: under a water sheet (u.w = its height + 10000) the light reaching the bottom
    // gathers into moving bright lines, strongest just under the surface and fading with depth.
    @if(LIGHTMAP && BSP_SUBMERGED)
    if (bsp.u.w > 0.0) {
        let depth = (bsp.u.w - 10000.0) - pbr_input.world_position.y;
        if (depth > 0.0) {
            let c = caustics(pbr_input.world_position.xz, view_bindings::globals.time);
            let k = (1.0 - smoothstep(0.5, 9.0, depth)) * smoothstep(0.0, 0.15, depth);
            pbr_input.lightmap_light *= 1.0 + c * k * 1.4;
        }
    }
    // Ambient Occlusion (postfx.rs): the world's light is its lightmap, so that's what corners darken.
    @if(SCREEN_SPACE_AMBIENT_OCCLUSION && LIGHTMAP)
    let ao = textureLoad(view_bindings::screen_space_ambient_occlusion_texture, vec2<i32>(in.position.xy), 0i).r;
    @if(SCREEN_SPACE_AMBIENT_OCCLUSION && LIGHTMAP)
    pbr_input.lightmap_light *= mix(1.0, ao, bsp.q.x);
    var out: FragmentOutput;
    if (pbr_input.material.flags & STANDARD_MATERIAL_FLAGS_UNLIT_BIT) == 0u {
        @if(BSP_CLASSIC_LIGHTS)
        out.color = classic_lighting(pbr_input);
        @if(!BSP_CLASSIC_LIGHTS)
        out.color = apply_pbr_lighting(pbr_input);
    } else {
        out.color = pbr_input.material.base_color;
    }
    // Highlights (metal tints them by its colour) and glow (bloom picks up what goes past white). Without remastered
    // lighting there's no highlight and no unlit glow, only the named glowing textures' (s.z, 0 or more).
    let base = pbr_input.material.base_color.rgb;
    @if(BSP_RELIGHT)
    let tint = mix(vec3<f32>(1.0), base * 2.0, bsp.r.w);
    @if(BSP_RELIGHT)
    out.color = vec4<f32>(out.color.rgb + spec * tint, out.color.a);
    @if(BSP_RELIGHT)
    let lum = dot(base, vec3<f32>(0.299, 0.587, 0.114));
    @if(BSP_RELIGHT)
    let glow = max(bsp.s.z, unlit_glow * smoothstep(0.35, 0.85, lum));
    @if(!BSP_RELIGHT)
    let glow = bsp.s.z;
    out.color = vec4<f32>(out.color.rgb + base * glow, out.color.a);
    @if(VERTEX_COLORS && VERTEX_UVS_A && BSP_WINDOWS)
    if (bsp.w.z > 0.5) {
        // (Its w: how much of the wall's own look it takes the place of.)
        let l = window_light(vin.uv, pbr_input.world_position.xyz, pbr_input.world_normal, base, u32(max(in.color.a - 0.5, 0.0)), view_bindings::globals.time);
        out.color = vec4<f32>(out.color.rgb * (1.0 - l.w) + l.rgb, out.color.a);
    }
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
    // Screen-Space Reflections (ssr.rs): the surface's reflectivity rides in the picture's alpha (0.5 .. 1).
    // Wet ground seen at a low angle gives back the dim glow of the city's sky: a little off the film, more off a pool.
    @if(BSP_WETS)
    if (film > 0.01) {
        let to_eye = normalize(view_bindings::view.world_position.xyz - pbr_input.world_position.xyz);
        let low = 1.0 - clamp(dot(normalize(mix(pbr_input.world_normal, mapped_n, 0.5)), to_eye), 0.0, 1.0);
        let fres = 0.02 + 0.98 * pow(low, 5.0);
        out.color += vec4<f32>(vec3<f32>(0.016, 0.018, 0.024) * fres * mix(0.6 * film, 1.0, puddle), 0.0);
    }
    var mirrors = bsp.u.z;
    // (The film mirrors lit walls and lamps only as a soft smear.)
    @if(BSP_WETS)
    if (max(pool_mirrors, film_mirrors) > 0.02) {
        mirrors = max(mirrors, max(pool_mirrors * 0.85, film_mirrors * 0.30));
    }
    if (mirrors > 0.0) {
        out.color = vec4<f32>(out.color.rgb, 1.0 - 0.5 * mirrors);
    }
    return out;
}
