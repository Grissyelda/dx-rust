// Water surfaces (see water.rs). Classic: the original's lit WetTexture, added. Modern Water: waves read from looping
// maps of a wind sea (crate imsim-water), light fading and scattering with depth, the plane's reflection stretched
// by the waves, foam.

import bevy_pbr::render::{
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing},
    forward_io::{VertexOutput, FragmentOutput},
    mesh_view_bindings::{view, globals},
    mesh_functions,
    view_transformations::{position_world_to_clip, depth_ndc_to_view_z},
};
@if(DEPTH_PREPASS)
import bevy_pbr::prepass::utils as prepass_utils;
@if(VIEW_TRANSMISSION_TEXTURE)
import bevy_pbr::render::mesh_view_bindings::{view_transmission_texture, view_transmission_sampler};

struct WaterParams {
    t: vec4<f32>,
    far: vec4<f32>,
    rings: array<vec4<f32>, 8>,
    m: vec4<f32>,
    tint: vec4<f32>,
    moon: vec4<f32>,
    grid: vec4<f32>,
    mask: vec4<f32>,
    heights: array<vec4<f32>, 4>,
    ssr: vec4<f32>,
    lamps: array<vec4<f32>, 16>,
    ocean: vec4<f32>,
    casc: array<vec4<f32>, 3>,
    shore: vec4<f32>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> water: WaterParams;
@group(constants::MATERIAL_BIND_GROUP) @binding(101) var reflection_texture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(102) var reflection_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(103) var mask_tex: texture_2d<u32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(104) var ocean_disp: texture_2d_array<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(105) var ocean_slope: texture_2d_array<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(106) var ocean_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(107) var foam_tex: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(108) var shore_tex: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(109) var shore_sampler: sampler;

// The water mask (water::build_mask) at a Bevy (x, z): bit 7 = water, bits 0-4 = its height's index.
fn mask_at(p: vec2<f32>) -> u32 {
    let q = floor((p - water.mask.xy) / max(water.mask.z, 1e-4));
    let dim = vec2<f32>(textureDimensions(mask_tex));
    if (q.x < 0.0 || q.y < 0.0 || q.x >= dim.x || q.y >= dim.y) {
        return 0u;
    }
    return textureLoad(mask_tex, vec2<i32>(q), 0).r;
}

fn in_mask(p: vec2<f32>) -> bool {
    let q = (p - water.mask.xy) / max(water.mask.z, 1e-4);
    return all(q >= vec2<f32>(0.0)) && all(q < vec2<f32>(textureDimensions(mask_tex)));
}

// The wave grid's centre for this view: the eye, snapped to the grid's step (water::grid_mesh).
fn grid_centre() -> vec2<f32> {
    return floor(view.world_position.xz / water.grid.z) * water.grid.z;
}

// A water face or the open sea gives way to the wave grid inside its square, where the mask has water.
fn under_grid(p: vec2<f32>) -> bool {
    if (water.grid.x < 0.5 || water.grid.x > 1.5 || water.m.x < 0.5) {
        return false;
    }
    let d = abs(p - grid_centre());
    if (max(d.x, d.y) >= water.grid.y) {
        return false;
    }
    return (mask_at(p) & 128u) != 0u;
}

const TAU: f32 = 6.2831853;

const PI: f32 = 3.14159265;
const FRAMES: f32 = 64.0;

// The long waves are drawn twice, the second time turned and stretched (its loop stretched to match), so their tile
// doesn't show: keep in step with water::SECOND.
const SECOND_TURN: vec2<f32> = vec2<f32>(0.766044, 0.642788);
const SECOND_SCALE: f32 = 1.265625;
const SECOND_PERIOD: f32 = 1.125;
const TWICE: f32 = 0.72;
// Where the wind blows (imsim-water's Sea).
const WIND: vec2<f32> = vec2<f32>(0.7317, 0.6816);

fn turn(p: vec2<f32>) -> vec2<f32> {
    return vec2<f32>(p.x * SECOND_TURN.x - p.y * SECOND_TURN.y, p.x * SECOND_TURN.y + p.y * SECOND_TURN.x);
}
fn unturn(p: vec2<f32>) -> vec2<f32> {
    return vec2<f32>(p.x * SECOND_TURN.x + p.y * SECOND_TURN.y, -p.x * SECOND_TURN.y + p.y * SECOND_TURN.x);
}

// One band of waves at p: slope (x, z), mean square slope, foam. The map's smaller copies average the slopes and
// their squares apart, so what a far pixel can no longer show as waves is still known as roughness.
fn band(c: i32, p: vec2<f32>, dx: vec2<f32>, dy: vec2<f32>, t: f32, stretch: f32) -> vec4<f32> {
    let k = water.casc[c];
    let f = fract(t / (k.y * stretch)) * FRAMES;
    let i = i32(f) % 64;
    let a = textureSampleGrad(ocean_slope, ocean_sampler, p * k.x, c * 64 + i, dx * k.x, dy * k.x);
    let b = textureSampleGrad(ocean_slope, ocean_sampler, p * k.x, c * 64 + (i + 1) % 64, dx * k.x, dy * k.x);
    let v = mix(a, b, fract(f));
    return vec4<f32>((v.xy * 2.0 - 1.0) * k.z, v.z * k.w, v.w);
}

// The long waves' push on the surface (metres), read at the vertex grid's own fineness.
fn push(p: vec2<f32>, t: f32) -> vec3<f32> {
    let k = water.casc[0];
    let f = fract(t / k.y) * FRAMES;
    let i = i32(f) % 64;
    let a = mix(textureSampleLevel(ocean_disp, ocean_sampler, p * k.x, i, 0.0), textureSampleLevel(ocean_disp, ocean_sampler, p * k.x, (i + 1) % 64, 0.0), fract(f)).xyz;
    let q = turn(p) / SECOND_SCALE;
    let f2 = fract(t / (k.y * SECOND_PERIOD)) * FRAMES;
    let j = i32(f2) % 64;
    let b = mix(textureSampleLevel(ocean_disp, ocean_sampler, q * k.x, j, 0.0), textureSampleLevel(ocean_disp, ocean_sampler, q * k.x, (j + 1) % 64, 0.0), fract(f2)).xyz;
    let bs = unturn(b.xz);
    return (a + vec3<f32>(bs.x, b.y, bs.y)) * TWICE;
}

// Rings: a wave train spreading at 1.6 m/s from where something hit the water, fading over ~3 s (its slope).
fn ring_slope(p: vec2<f32>, t: f32) -> vec2<f32> {
    var g = vec2<f32>(0.0);
    for (var i = 0; i < 8; i++) {
        let r = water.rings[i];
        let age = t - r.z;
        if (r.w <= 0.0 || age < 0.0 || age > 4.0) {
            continue;
        }
        let v = p - r.xy;
        let dist = length(v);
        let x = dist - age * 1.6;
        let env = exp(-x * x * 6.0) * exp(-age * 0.9) * r.w;
        let k = TAU / 0.45;
        g += select(vec2<f32>(0.0), v / dist, dist > 1e-3) * -env * sin(x * k) * 0.35;
    }
    return g;
}

// Smooth value noise (foam breakup).
fn vnoise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = hash2(i);
    let b = hash2(i + vec2<f32>(1.0, 0.0));
    let c = hash2(i + vec2<f32>(0.0, 1.0));
    let d = hash2(i + vec2<f32>(1.0, 1.0));
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

fn hash2(c: vec2<f32>) -> f32 {
    return fract(sin(dot(c, vec2<f32>(127.1, 311.7))) * 43758.5453);
}

// Raindrop rings: in each 0.4 m cell a drop lands at a random spot and time; a ring spreads and fades in 0.6 s.
fn rain_rings(p: vec2<f32>, t: f32, amount: f32) -> vec2<f32> {
    var g = vec2<f32>(0.0);
    if (amount <= 0.001) {
        return g;
    }
    // A ring grows to 0.385 m (+ its 0.05 m ripple); cells are bigger than that so the 3x3 lookup never clips one
    // into a square.
    let cell = 0.5;
    let base = floor(p / cell);
    for (var j = -1; j <= 1; j++) {
        for (var i = -1; i <= 1; i++) {
            let c = base + vec2<f32>(f32(i), f32(j));
            let h = hash2(c);
            if (h > amount * 1.2 + 0.05) {
                continue;
            }
            let centre = (c + vec2<f32>(hash2(c + 3.1), hash2(c + 7.7))) * cell;
            let period = 0.6 + h * 0.5;
            let age = fract(t / period + h) * period;
            let v = p - centre;
            let d = length(v);
            let x = d - age * 0.35;
            let env = exp(-x * x * 900.0) * (1.0 - age / period);
            let dh = -env * sin(x * 90.0) * 2.5;
            g += select(vec2<f32>(0.0), v / max(d, 1e-4) * dh, d > 1e-4);
        }
    }
    return g * 0.08;
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    let t = globals.time;
    // The wave grid where there's water; the flat faces everywhere else.
    if (water.grid.x > 1.5) {
        if ((mask_at(in.world_position.xz) & 128u) == 0u) {
            discard;
        }
    } else if (under_grid(in.world_position.xz)) {
        discard;
    }
    if (water.m.x > 0.5) {
        return modern_water(in, is_front, t);
    }
    // Classic: the original's water - its WetTexture (animated on the CPU like the engine did: watertex.rs) drawn
    // PF_Translucent, added onto what's below, as dark as its lit picture. No swell, rings or glints of ours.
    var pbr_input = pbr_input_from_standard_material(in, is_front);
    var color = apply_pbr_lighting(pbr_input);
    color = main_pass_post_lighting_processing(pbr_input, color);
    let to_eye = view.world_position.xyz - in.world_position.xyz;
    var out: FragmentOutput;
    if (water.far.z > 0.5) {
        out.color = vec4<f32>(color.rgb * water.far.z + vec3<f32>(0.3, 0.0, 0.0), 1.0);
        return out;
    }
    // Keep the alpha main_pass_post_lighting_processing left: Bevy draws AlphaMode::Add with the premultiplied blend
    // and an alpha of 0 is what makes it add (an alpha of 1 covered what's under the water: issue #13).
    let lit = color.rgb * water.t.z;
    out.color = vec4<f32>(lit, color.a);
    return out;
}

// How far the shore (or a wall, a hull standing in the map) is, metres (12.75 = that or more), and how open to the sky
// the water is here (0 under a roof .. 1).
fn shore_at(p: vec2<f32>) -> vec2<f32> {
    if (water.shore.z <= 0.0) {
        return vec2<f32>(12.75, 1.0);
    }
    let uv = (p - water.shore.xy) / (water.shore.z * vec2<f32>(textureDimensions(shore_tex)));
    if (any(uv < vec2<f32>(0.0)) || any(uv > vec2<f32>(1.0))) {
        return vec2<f32>(12.75, 1.0);
    }
    return textureSampleLevel(shore_tex, shore_sampler, uv, 0.0).rg * vec2<f32>(12.75, 1.0);
}

// The reflection's picture takes in this much more than the view (mirror.rs WATER_WIDER).
const WIDER: f32 = 1.3;

// Where a direction falls in this view (uv; z > 0 when it is in front).
fn dir_uv(d: vec3<f32>) -> vec3<f32> {
    let c = view.clip_from_world * vec4<f32>(d, 0.0);
    return vec3<f32>(c.x / max(c.w, 1e-3) * 0.5 + 0.5, 0.5 - c.y / max(c.w, 1e-3) * 0.5, c.w);
}

// What the water mirrors in direction r (up from the surface): the reflection camera's picture is the view from below,
// left to right. `way` = the way from the eye to the water, and how far what's mirrored lies (metres): a ray that
// starts out there and not at the eye, so walls close by are met where they stand and not seen under.
// `lod`: which of the picture's smaller copies (softmirror.rs).
fn mirrored(r: vec3<f32>, dark: vec3<f32>, way: vec4<f32>, lod: f32) -> vec3<f32> {
    let q = mirror_uv(r, way);
    let uv = clamp(q.xy, vec2<f32>(0.002), vec2<f32>(0.998));
    let c = textureSampleLevel(reflection_texture, reflection_sampler, uv, lod).rgb;
    return select(dark, c, q.z > 0.0);
}

fn mirror_uv(r: vec3<f32>, way: vec4<f32>) -> vec3<f32> {
    let q = dir_uv(normalize(way.xyz + vec3<f32>(r.x, -r.y, r.z) * way.w));
    return vec3<f32>(0.5 - (q.x - 0.5) / WIDER, 0.5 + (q.y - 0.5) / WIDER, q.z);
}

fn scene_color(px: vec2<f32>) -> vec3<f32> {
    let uv = (px - view.viewport.xy) / view.viewport.zw;
    var c = vec3<f32>(0.0);
    @if(VIEW_TRANSMISSION_TEXTURE)
    c = textureSampleLevel(view_transmission_texture, view_transmission_sampler, uv, 0.0).rgb;
    return c;
}

// A light's glint on water whose waves tilt with variance a2 / 2 (GGX), times what is mirrored (2 % head on).
fn glint(n: vec3<f32>, v: vec3<f32>, l: vec3<f32>, a2: f32) -> f32 {
    let h = normalize(l + v);
    let nh = clamp(dot(n, h), 0.0, 1.0);
    let q = nh * nh * (a2 - 1.0) + 1.0;
    let f = 0.02 + 0.98 * pow(1.0 - clamp(dot(v, h), 0.0, 1.0), 5.0);
    return a2 / (PI * q * q) * f * 0.25 / max(max(dot(n, v), dot(n, l)), 0.12);
}

// Modern Water. The surface is a wind sea read from looping maps; under it one layer of water: each colour of light
// fades by how far it goes through (red first), and what the water scatters back takes its place - so shallows
// show their bed, bluer with depth, and deep water its own colour, brighter under lamps and through the crests. Over it
// the reflection, stretched by the waves as real water does, and foam where crests break and along walls.
fn modern_water(in: VertexOutput, is_front: bool, t: f32) -> FragmentOutput {
    let p = in.world_position.xz;
    let dx = dpdx(p);
    let dy = dpdy(p);
    let to_eye = view.world_position.xyz - in.world_position.xyz;
    let dist = length(to_eye);
    let v = to_eye / max(dist, 1e-4);
    // Which side of the surface this is: by the wave's own face, not by the eye's height (a crest higher than the eye is
    // still seen from outside).
    var face = cross(dpdx(in.world_position.xyz), dpdy(in.world_position.xyz));
    face = select(face, -face, face.y < 0.0);
    let above = dot(face, to_eye) >= 0.0;
    let grid = water.grid.x > 1.5;
    let mask = mask_at(p);
    // Water without the sky above it (water::build_mask leaves it out): still, lit by its own lightmap.
    let sea = !in_mask(p) && abs(in.world_position.y - water.shore.w) < 0.05;
    let indoor = water.grid.x < 0.5 || (!grid && (mask & 128u) == 0u && !sea);
    let storm = water.m.z;
    let near_by = shore_at(p);
    let shore = near_by.x;
    let open = near_by.y;

    // ---- the waves
    var g = vec2<f32>(0.0);
    var rough = 0.0;
    var breaking = 0.0;
    if (water.ocean.x > 0.5) {
        // Gusts: patches of rougher and smoother water drifting with the wind.
        let gust = 0.6 + 0.8 * vnoise(p * 0.021 + vec2<f32>(t * 0.03, t * 0.017));
        var amp = water.ocean.yzw * vec3<f32>(1.0, mix(1.0, gust, 0.6), gust);
        if (indoor) {
            amp = vec3<f32>(0.0, 0.10, 0.30);
        }
        // Long waves die down against the shore.
        amp.x *= mix(0.45, 1.0, smoothstep(0.0, 6.0, shore)) * mix(0.25, 1.0, open);
        amp.y *= mix(0.5, 1.0, open);
        if (amp.x > 0.0) {
            let a = band(0, p, dx, dy, t, 1.0);
            let q = band(0, turn(p) / SECOND_SCALE, turn(dx) / SECOND_SCALE, turn(dy) / SECOND_SCALE, t, SECOND_PERIOD);
            let k = amp.x * TWICE;
            g += (a.xy + unturn(q.xy)) * k;
            rough += (max(a.z - dot(a.xy, a.xy), 0.0) + max(q.z - dot(q.xy, q.xy), 0.0)) * k * k;
            breaking = max(a.w, q.w);
        }
        let b = band(1, p, dx, dy, t, 1.0);
        g += b.xy * amp.y;
        rough += max(b.z - dot(b.xy, b.xy), 0.0) * amp.y * amp.y;
        breaking = breaking * 0.7 + b.w * 0.3;
        let c = band(2, p, dx, dy, t, 1.0);
        g += c.xy * amp.z;
        rough += max(c.z - dot(c.xy, c.xy), 0.0) * amp.z * amp.z;
    }
    let near = 1.0 / (1.0 + dist * dist * 0.004);
    g += ring_slope(p, t) * near;
    if (dist < 48.0) {
        g += rain_rings(p, t, water.ssr.w * open) * near * (1.0 - smoothstep(30.0, 48.0, dist));
    }
    let up = select(-1.0, 1.0, above);
    let n = normalize(vec3<f32>(-g.x, 1.0, -g.y)) * up;

    // How much of the mirrored picture this pixel takes in (its neighbours mirror other spots): a sharp picture read
    // there would sparkle.
    var mirror_dir = reflect(-v, n);
    // A facet turned so far that it looks down sees more water: turned up again.
    mirror_dir.y = max(abs(mirror_dir.y), 0.015);
    let mirror_way = vec4<f32>(-to_eye, mix(10.0, 400.0, open));
    let mirror_px = mirror_uv(mirror_dir, mirror_way).xy * vec2<f32>(textureDimensions(reflection_texture));
    let step_x = length(dpdx(mirror_px));
    let step_y = length(dpdy(mirror_px));
    let step_long = max(step_x, step_y);
    // (Mostly by its narrow way: the long way is up the streaks, read several times below.)
    let mirror_lod = log2(max(max(min(step_x, step_y), step_long * 0.18), 1.0));

    // ---- how much water is behind this pixel, and what the waves bend into view there
    var path = 1000.0;
    var under = vec3<f32>(0.0);
    let solid = grid && (mask & 64u) != 0u;
    @if(DEPTH_PREPASS)
    {
        let here_z = -depth_ndc_to_view_z(in.position.z);
        let per_z = dist / max(here_z, 1e-3);
        let straight = prepass_utils::prepass_depth(vec4<f32>(in.position.xy, 0.0, 0.0), 0u);
        let sz = select(1.0e6, -depth_ndc_to_view_z(straight), straight > 0.0);
        path = max(sz - here_z, 0.0) * per_z;
        // The ray bends toward the vertical going in: things below shift with the slope, more the deeper they lie.
        let reach = min(path, 6.0);
        let ahead = normalize(vec2<f32>(-v.x, -v.z) + vec2<f32>(1e-5, 0.0));
        let bend = vec2<f32>(dot(g, view.world_from_view[0].xz), -dot(g, ahead) * v.y);
        var px = in.position.xy + bend * view.viewport.w * view.clip_from_view[1][1] * 0.5 * 0.25 * reach / (reach + dist);
        px = clamp(px, view.viewport.xy + vec2<f32>(0.5), view.viewport.xy + view.viewport.zw - vec2<f32>(0.5));
        let sd = prepass_utils::prepass_depth(vec4<f32>(px, 0.0, 0.0), 0u);
        let z2 = select(1.0e6, -depth_ndc_to_view_z(sd), sd > 0.0);
        if (z2 > here_z) {
            path = (z2 - here_z) * per_z;
        } else {
            // Something standing in front of the water: not pulled in.
            px = in.position.xy;
        }
        under = scene_color(px);
    }
    if (!above) {
        // From below: the world above in a round window overhead (everything from horizon to horizon squeezed into
        // some 97 degrees), bright-rimmed and torn by the waves; outside it the surface mirrors the deep.
        let c = clamp(dot(n, v), 0.0, 1.0);
        let window = smoothstep(0.62, 0.72, c);
        let rim = exp(-pow((c - 0.70) / 0.05, 2.0));
        let murk = vec3<f32>(0.0011, 0.0066, 0.0094);
        var px = in.position.xy + vec2<f32>(dot(g, view.world_from_view[0].xz), dot(g, view.world_from_view[1].xz)) * view.viewport.w * 0.22;
        px = clamp(px, view.viewport.xy + vec2<f32>(0.5), view.viewport.xy + view.viewport.zw - vec2<f32>(0.5));
        // The night sky's own glow comes down through it, and lamps near the water set it alight.
        var glow = vec3<f32>(0.0);
        for (var i = 0; i < 8; i += 1) {
            let lp = water.lamps[i * 2];
            if (lp.w > 0.0) {
                let to_l = lp.xyz - in.world_position.xyz;
                let dl = length(to_l);
                let k = pow(clamp(dot(normalize(to_l / dl + vec3<f32>(g.x, 0.0, g.y) * 1.5), -v), 0.0, 1.0), 24.0);
                glow += water.lamps[i * 2 + 1].rgb * k * clamp(1.0 - dl / (lp.w * 1.5), 0.0, 1.0);
            }
        }
        let out_there = scene_color(px) * 0.9 + murk * vec3<f32>(1.6, 1.5, 1.6) + glow * 0.8;
        let deep = murk * (0.7 + 1.2 * clamp(0.5 + dot(g, v.xz) * 2.5, 0.0, 1.5));
        var seen = mix(deep, out_there, window) + (murk * 2.5 + glow * 0.2) * rim;
        // The water between here and it.
        let gone = exp(-vec3<f32>(0.21, 0.082, 0.066) * dist);
        seen = seen * gone + murk * (1.0 - gone);
        var below: FragmentOutput;
        below.color = vec4<f32>(seen, select(1.0 - window * 0.7 * gone.g, 1.0, water.ssr.x > 0.5));
        return below;
    }

    // ---- the light arriving
    // Lamps, muzzle flashes and the flashlight among Bevy's lights leave their glints (and, indoors, the lightmap
    // lights the water).
    var pbr_input = pbr_input_from_standard_material(in, is_front);
    let picture = pbr_input.material.base_color.rgb;
    pbr_input.N = n;
    pbr_input.material.specular_transmission = 0.0;
    pbr_input.material.perceptual_roughness = clamp(pow(0.0036 + 2.0 * rough, 0.25), 0.08, 0.6);
    pbr_input.material.base_color = select(vec4<f32>(0.0, 0.0, 0.0, 1.0), vec4<f32>(picture, 1.0), indoor);
    if (!indoor) {
        // Not the lightmap: each sheet has its own coarse block, whose edges showed as patches across a harbour.
        pbr_input.lightmap_light = vec3<f32>(0.0);
    }
    var lit = apply_pbr_lighting(pbr_input).rgb;
    // (A lightning flash on the waves dazzles; it doesn't burn a white field into them.)
    lit = lit / (1.0 + 0.9 * max(lit.r, max(lit.g, lit.b)));
    let a2 = 0.0009 + 2.0 * rough;
    var light = vec3<f32>(0.0);
    var glints = vec3<f32>(0.0);
    for (var i = 0; i < 8; i += 1) {
        let lp = water.lamps[i * 2];
        if (lp.w <= 0.0) {
            continue;
        }
        let to_l = lp.xyz - in.world_position.xyz;
        let dl = length(to_l);
        let lc = water.lamps[i * 2 + 1].rgb;
        let r1 = clamp(1.0 - dl / lp.w, 0.0, 1.0);
        light += lc * r1 * clamp(to_l.y / dl * 0.8 + 0.2, 0.0, 1.0);
        let r2 = clamp(1.0 - dl / (lp.w * 2.0), 0.0, 1.0);
        if (r2 > 0.0) {
            glints += lc * min(glint(n, v, to_l / dl, a2), 6.0) * r2 * r2;
        }
    }
    let l = normalize(water.moon.xyz);
    glints += vec3<f32>(0.75, 0.84, 1.0) * min(glint(n, v, l, a2) * 0.14, 2.5) * water.moon.w;

    // ---- the water itself
    // What a metre takes out of red, green and blue (absorbed and scattered away): a silty harbour, clearer indoors.
    let take = select(vec3<f32>(0.62, 0.21, 0.17), vec3<f32>(0.30, 0.10, 0.08), indoor);
    // The bed is lit as if there were no water over it: its light came down through the water too.
    var passed = exp(-take * (path + path * v.y * 0.7));
    if (solid) {
        // A sheet that was solid in the original: the bed under it was never meant to be seen.
        passed = vec3<f32>(0.0);
    }
    // Scattered back toward the eye: the sky's light (the deep colour), more of it where the waves lean toward the
    // eye or stand up thin with the light behind them, and the lamps' light as it sinks in.
    var body = water.tint.rgb;
    var crest = 0.0;
    if (grid) {
        let k = mask & 31u;
        let base = water.heights[k / 4u][k % 4u];
        crest = clamp((in.world_position.y - base) / (0.16 * max(water.ocean.y, 0.5)), -1.0, 1.5);
    }
    let lean = dot(g, v.xz);
    // Seen from straight above there is no lean to shade the waves: there the moonlit side of each one is lighter.
    let toward = -dot(g, l.xz) * (0.6 + 4.4 * v.y * v.y);
    body *= clamp(1.0 + crest * 0.7 + lean * 7.0 + toward, 0.2, 5.0);
    if (!indoor) {
        // Silt hangs in slow clouds: greener and lighter where it's thick.
        let silt = vnoise(p * 0.045 + vec2<f32>(t * 0.006, 0.0)) * 0.65 + vnoise(turn(p) * 0.13 - WIND * t * 0.012) * 0.35;
        body *= mix(vec3<f32>(0.80, 0.78, 0.86), vec3<f32>(1.30, 1.26, 1.10), smoothstep(0.2, 0.8, silt));
    }
    body += water.tint.rgb * vec3<f32>(0.6, 1.3, 1.1) * pow(max(crest, 0.0), 2.0) * (1.0 - v.y) * 2.0;
    // From high up and far off the night sea is all but black.
    body *= mix(1.0, 0.45, smoothstep(25.0, 180.0, dist));
    // Shallower water along walls and shores scatters more of the light off its bed.
    body *= 1.0 + 0.6 * exp(-shore * 0.5);
    body += light * vec3<f32>(0.010, 0.030, 0.032) * clamp(1.0 + lean * 2.0, 0.4, 2.0);
    if (indoor) {
        body = lit * water.t.z * 0.8;
    }
    var col = under * passed + body * (1.0 - passed);
    var alpha = 1.0 - passed.g;

    // ---- the reflection
    // Fresnel averaged over the waves a pixel holds (Bruneton et al. 2010): a rough sea never quite becomes a mirror.
    let sv = sqrt(rough);
    let nv = max(dot(n, v), 0.0) + 0.02;
    let fres = 0.02 + 0.98 * pow(clamp(1.0 - nv, 0.0, 1.0), 5.0 * exp(-2.69 * sv)) / (1.0 + 22.7 * pow(sv, 1.5));
    let dark = vec3<f32>(0.004, 0.006, 0.011);
    var refl = dark;
    if (water.m.y > 0.5) {
        let r = mirror_dir;
        // The waves too small for this pixel smear the picture along the line of sight: lights become long streaks.
        // (Six readings up the streak, each of a copy of the picture coarse enough to reach the next.)
        let smear = min(sv * 2.0, 0.35);
        let apart = smear * 0.55 * f32(textureDimensions(reflection_texture).y) * view.clip_from_view[1][1] * 0.5 / WIDER;
        let lod = clamp(max(mirror_lod, log2(max(apart, 1.0)) - 2.3), 0.0, 5.0);
        if (smear > 0.012) {
            refl = mirrored(normalize(vec3<f32>(r.x, max(r.y - smear * 0.55, 0.01), r.z)), dark, mirror_way, lod) * 0.18
                + mirrored(r, dark, mirror_way, lod) * 0.26
                + mirrored(normalize(vec3<f32>(r.x, r.y + smear * 0.55, r.z)), dark, mirror_way, lod) * 0.22
                + mirrored(normalize(vec3<f32>(r.x, r.y + smear * 1.1, r.z)), dark, mirror_way, lod) * 0.16
                + mirrored(normalize(vec3<f32>(r.x, r.y + smear * 1.65, r.z)), dark, mirror_way, lod) * 0.11
                + mirrored(normalize(vec3<f32>(r.x, r.y + smear * 2.2, r.z)), dark, mirror_way, lod) * 0.07;
        } else {
            refl = mirrored(r, dark, mirror_way, lod);
        }
    }
    col = mix(col, refl, fres);
    alpha = mix(alpha, 1.0, fres);
    if (indoor) {
        col += glints * 0.5;
    } else {
        col += glints + lit;
    }

    // ---- foam
    var cover = 0.0;
    if (!indoor) {
        let first = 0.62 - storm * 0.42;
        cover = smoothstep(first, first + 0.45, breaking) * (0.35 + storm * 0.5);
        // Along walls and shores it gathers, and laps in and out with the waves.
        let lap = 0.35 + 0.35 * sin(t * 0.9 + vnoise(p * 0.35) * 6.0) + crest * 0.25;
        cover = max(cover, (1.0 - smoothstep(0.0, 0.5 + lap, shore)) * 0.55);
        // Round what stands or floats in the water.
        cover = max(cover, (1.0 - smoothstep(0.02, 0.35, path * max(v.y, 0.15))) * 0.5);
    }
    // Whitecaps: in a rising sea the tallest crests spill over in ragged lines, and what they spill lies on their backs
    // a while, drawn out into streaks by the wind (the surface's height here now, and a moment ago).
    if (!indoor && storm > 0.1 && open > 0.3 && dist < 300.0) {
        let w = vec2<f32>(dot(p, WIND), dot(p, vec2<f32>(-WIND.y, WIND.x)));
        let wx = vec2<f32>(dot(dx, WIND), dot(dx, vec2<f32>(-WIND.y, WIND.x)));
        let wy = vec2<f32>(dot(dy, WIND), dot(dy, vec2<f32>(-WIND.y, WIND.x)));
        let fine = textureSampleGrad(foam_tex, ocean_sampler, w * vec2<f32>(0.9, 0.55), wx * vec2<f32>(0.9, 0.55), wy * vec2<f32>(0.9, 0.55)).r;
        let long = textureSampleGrad(foam_tex, ocean_sampler, w * vec2<f32>(0.07, 0.42), wx * vec2<f32>(0.07, 0.42), wy * vec2<f32>(0.07, 0.42)).r;
        let froth = textureSampleGrad(foam_tex, ocean_sampler, turn(p) * 2.7, turn(dx) * 2.7, turn(dy) * 2.7).r;
        let speck = fine * 0.6 + froth * 0.4;
        // Gusts choose which crests go; the small waves riding on them make the line ragged.
        let gusty = 0.75 + 0.6 * vnoise(p * 0.05 - WIND * t * 0.25);
        let limit = mix(0.21, 0.105, storm) / gusty;
        let ragged = (vnoise(w * vec2<f32>(1.3, 0.6)) - 0.5) * 0.09 + (speck - 0.5) * 0.05 + dot(g, WIND) * 0.07;
        let now = push(p, t).y + ragged;
        let before = push(p, t - 1.1).y;
        let thick = smoothstep(limit, limit + 0.08, now);
        let line = smoothstep(1.0 - thick, 1.3 - thick * 0.75, speck) * (0.3 + 0.7 * froth) * smoothstep(0.0, 0.15, thick);
        let trail = smoothstep(limit - 0.02, limit + 0.06, before) * smoothstep(0.42, 0.9, long) * smoothstep(0.2, 0.8, speck) * 0.5;
        // And in the thick of it, windrows: threads of old foam strung out along the wind, wandering, broken up, thick
        // here and gone there.
        let stray = w + vec2<f32>(0.0, (vnoise(w * vec2<f32>(0.10, 0.22)) - 0.5) * 3.0);
        let thread = textureSampleGrad(foam_tex, ocean_sampler, stray * vec2<f32>(0.045, 0.75), wx * vec2<f32>(0.045, 0.75), wy * vec2<f32>(0.045, 0.75)).r;
        let there = smoothstep(0.5, 0.85, vnoise(w * vec2<f32>(0.035, 0.16) - vec2<f32>(t * 0.05, 0.0)));
        let streaks = smoothstep(0.55, 1.0, thread) * there * smoothstep(0.15, 0.75, speck) * smoothstep(0.5, 1.0, storm) * 0.14;
        let caps = max(max(line, trail), streaks) * open * (1.0 - smoothstep(200.0, 300.0, dist));
        let white = water.tint.rgb * vec3<f32>(170.0, 46.0, 30.0) + light * 0.05;
        col = mix(col, white, min(caps, 0.9));
        alpha = max(alpha, min(caps, 0.9));
    }
    if (cover > 0.004) {
        let fp = p + g * 0.5;
        let lace = textureSampleGrad(foam_tex, ocean_sampler, fp * 0.31, dx * 0.31, dy * 0.31).r * 0.62
            + textureSampleGrad(foam_tex, ocean_sampler, turn(fp) * 0.83 + t * 0.01, turn(dx) * 0.83, turn(dy) * 0.83).r * 0.38;
        let on = smoothstep(1.0 - cover, 1.0 - cover + 0.35, lace) * min(cover * 3.0, 1.0);
        let white = water.tint.rgb * vec3<f32>(60.0, 21.0, 15.0) * (0.5 + lace) + light * 0.035;
        col = mix(col, white, on * 0.8);
        alpha = max(alpha, on * 0.8);
    }

    var out: FragmentOutput;
    out.color = vec4<f32>(col, select(alpha, 1.0, water.ssr.x > 0.5));
    // DXVIEW_WATER_DEBUG=2: the reflection alone; 3: the depth through the water; 4: the slopes; 5: roughness, foam, shore.
    if (water.far.z > 1.5) {
        out.color = vec4<f32>(refl * 3.0, 1.0);
    }
    if (water.far.z > 2.5) {
        out.color = vec4<f32>(vec3<f32>(1.0 - exp(-path * 0.2)), 1.0);
    }
    if (water.far.z > 3.5) {
        out.color = vec4<f32>(g * 1.5 + 0.3, crest * 0.3 + 0.3, 1.0);
    }
    if (water.far.z > 4.5) {
        out.color = vec4<f32>(sv * 2.0, cover, shore / 12.75, 1.0);
    }
    return out;
}

struct Vertex {
    @builtin(instance_index) instance_index: u32,
    @location(0) position: vec3<f32>,
    @if(VERTEX_NORMALS)
    @location(1) normal: vec3<f32>,
    @if(VERTEX_UVS_A)
    @location(2) uv: vec2<f32>,
    @if(VERTEX_UVS_B)
    @location(3) uv_b: vec2<f32>,
    @if(VERTEX_COLORS)
    @location(5) color: vec4<f32>,
};

// Modern Water: the surface itself moves with the swell (far.w metres per unit of swell; 0 = flat as the original).
@vertex
fn vertex(vertex: Vertex) -> VertexOutput {
    var out: VertexOutput;
    let ii = vertex.instance_index;
    let world_from_local = mesh_functions::get_world_from_local(ii);
    var wp = mesh_functions::mesh_position_local_to_world(world_from_local, vec4<f32>(vertex.position, 1.0));
    @if(VERTEX_NORMALS)
    out.world_normal = mesh_functions::mesh_normal_local_to_world(vertex.normal, ii);
    @if(VERTEX_NORMALS)
    if (water.grid.x > 1.5) {
        // The wave grid: round this view's eye, at the water's height the mask gives, with the swell - fading to
        // nothing at the square's edge, where the flat faces take over.
        let c = grid_centre();
        wp = vec4<f32>(vertex.position.x + c.x, 0.0, vertex.position.z + c.y, 1.0);
        let k = mask_at(wp.xz) & 31u;
        wp.y = water.heights[k / 4u][k % 4u];
        let edge = max(abs(vertex.position.x), abs(vertex.position.z)) / water.grid.y;
        // The waves flatten out where the grid's steps no longer carry them (the shading keeps them), before its edge.
        let de = length(view.world_position.xz - wp.xz);
        let fade = (1.0 - smoothstep(0.6, 0.95, edge)) * (1.0 - smoothstep(40.0, 85.0, de));
        if (water.ocean.x > 0.5 && fade > 0.0) {
            let near_by = shore_at(wp.xz);
            let calm = mix(0.45, 1.0, smoothstep(0.0, 6.0, near_by.x)) * mix(0.25, 1.0, near_by.y);
            wp += vec4<f32>(push(wp.xz, globals.time) * water.ocean.y * fade * calm, 0.0);
        }
        out.world_normal = vec3<f32>(0.0, 1.0, 0.0);
    }
    // The flat sheets and the open sea stay flat: their triangles are tens to hundreds of metres across, so moving
    // their corners with the swell (the old storm rule ran it out to 900 m) tilted whole faces - facets and lines
    // across the far water. The wave grid carries the swell near the eye; out here the shading does.
    out.world_position = wp;
    out.position = position_world_to_clip(wp.xyz);
    @if(VERTEX_UVS_A)
    out.uv = vertex.uv;
    @if(VERTEX_UVS_B)
    out.uv_b = vertex.uv_b;
    @if(VERTEX_COLORS)
    out.color = vertex.color;
    @if(VERTEX_OUTPUT_INSTANCE_INDEX)
    out.instance_index = ii;
    @if(VISIBILITY_RANGE_DITHER)
    out.visibility_range_dither = mesh_functions::get_visibility_range_dither_level(ii, world_from_local[3]);
    return out;
}
