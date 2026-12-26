// The Statue of Liberty in floodlight (statue.rs). The model's own picture gives the colour, the torn metal and the painted
// folds; the copper's plates, seams and streaks are added here, at their real sizes.
// Vertex data: uv the picture's, uv_b.x how open the spot is, colour how much of each near lamp reaches it.

import bevy_pbr::render::{
    forward_io::VertexOutput,
    mesh_view_bindings::view,
};

struct StatueParams {
    near: array<vec4<f32>, 4>,
    far: array<vec4<f32>, 4>,
    moon: vec4<f32>,
    // x lightning now, y wetness, z the foot's height, w the statue's height.
    now: vec4<f32>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> p: StatueParams;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var picture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var picture_sampler: sampler;

fn hash2(c: vec2<f32>) -> f32 {
    let q = fract(vec3<f32>(c.xyx) * vec3<f32>(0.1031, 0.1030, 0.0973));
    let r = q + dot(q, q.yzx + 33.33);
    return fract((r.x + r.y) * r.z);
}
fn noise2(x: vec2<f32>) -> f32 {
    let i = floor(x);
    let f = fract(x);
    let u = f * f * (3.0 - 2.0 * f);
    return mix(mix(hash2(i), hash2(i + vec2<f32>(1.0, 0.0)), u.x), mix(hash2(i + vec2<f32>(0.0, 1.0)), hash2(i + vec2<f32>(1.0, 1.0)), u.x), u.y);
}
fn luma(c: vec3<f32>) -> f32 {
    return dot(c, vec3<f32>(0.3, 0.59, 0.11));
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let wp = in.world_position.xyz;
    let look = normalize(view.world_position.xyz - wp);
    var n = normalize(in.world_normal);
    let tex = textureSample(picture, picture_sampler, in.uv).rgb;
    let broad = textureSampleLevel(picture, picture_sampler, in.uv, 4.0).rgb;
    let lum = luma(tex);
    // Torn open: the dark iron frame inside.
    let torn = 1.0 - smoothstep(0.012, 0.05, lum);

    // The painted folds as relief: brighter is further out.
    let h = clamp(lum / max(luma(broad), 0.02), 0.0, 2.0);
    let dx = dpdx(wp);
    let dy = dpdy(wp);
    let r1 = cross(dy, n);
    let r2 = cross(n, dx);
    let det = dot(dx, r1);
    let foot = max(length(dx), length(dy));
    let slope = (sign(det) * (dpdx(h) * r1 + dpdy(h) * r2)) / max(abs(det), 1e-6);
    // (Her fallen head is a small thing beside her.)
    n = normalize(n - slope * 0.30 * clamp(p.now.w / 40.0, 0.12, 1.0) / (1.0 + foot * 2.0));

    // Copper plates: rows some 2.3 m high, each row's seams shifted, no two plates hammered quite alike.
    let round_ = atan2(n.x, n.z);
    let row = floor(wp.y / 2.3);
    let along = round_ * 3.2 + dot(wp.xz, vec2<f32>(cos(round_), -sin(round_))) * 0.42 + hash2(vec2<f32>(row, 3.0)) * 7.0;
    let plate = vec2<f32>(floor(along), row);
    let a = hash2(plate + 11.0);
    let b = hash2(plate + 47.0);
    n = normalize(n + (vec3<f32>(a, b, hash2(plate + 83.0)) - 0.5) * 0.10 * (1.0 - torn));
    let edge_v = abs(fract(wp.y / 2.3) - 0.5) * 2.3;
    let seam = smoothstep(1.15 - max(0.05, foot), 1.15, edge_v) * clamp(0.06 / max(foot, 0.06), 0.0, 1.0);

    // Its green, less the light painted into it; streaked by a century and a half of rain.
    var skin = mix(tex, tex * clamp(luma(broad) / max(lum, 0.03), 0.4, 1.8), 0.45);
    let grey = luma(skin);
    skin = mix(vec3<f32>(grey), skin, 0.80);
    let streak = noise2(vec2<f32>(along * 6.0, wp.y * 0.16)) * 0.6 + noise2(vec2<f32>(along * 17.0, wp.y * 0.4 + 9.0)) * 0.4;
    skin *= mix(vec3<f32>(0.66, 0.70, 0.68), vec3<f32>(1.12, 1.10, 1.06), smoothstep(0.25, 0.75, streak));
    skin *= 0.90 + 0.20 * a;
    // Browner where rain doesn't wash it.
    skin = mix(skin, vec3<f32>(luma(skin)) * vec3<f32>(0.80, 0.62, 0.45), 0.45 * smoothstep(0.75, 0.35, in.uv_b.x));
    skin *= 1.0 - 0.45 * seam;
    skin *= 1.0 - 0.25 * p.now.y;
    skin = mix(skin, tex * 0.6, torn);

    let open = in.uv_b.x;
    let up = 0.5 + 0.5 * n.y;
    // The night round her: city glow from below, a little sky, the moon, and lightning.
    var light = mix(vec3<f32>(0.020, 0.016, 0.013), vec3<f32>(0.012, 0.015, 0.023), up) * open;
    light += vec3<f32>(0.030, 0.036, 0.050) * p.moon.w * max(dot(n, p.moon.xyz), 0.0) * open;
    light += vec3<f32>(0.55, 0.62, 0.80) * p.now.x * (0.25 + 0.75 * abs(n.x)) * open;
    var shine = vec3<f32>(0.0);
    let rough = mix(0.50, 0.30, p.now.y);
    let a2 = rough * rough * rough * rough;
    for (var i = 0; i < 8; i++) {
        let near = i < 4;
        let l = select(p.far[i & 3], p.near[i & 3], near);
        let to = l.xyz - wp;
        let d = length(to);
        let dir = to / d;
        // (Lamps are a couple of metres across: their light creeps a little past the edge.)
        let nl = max(dot(n, dir) + 0.06, 0.0) / 1.06;
        if (nl <= 0.0) {
            continue;
        }
        let reach = select(3400.0 / (1500.0 + d * d), 240.0 / (90.0 + d * d), near);
        let seen = select(smoothstep(0.15, 0.75, open), in.color[i & 3], near);
        let warm = select(vec3<f32>(0.93, 1.0, 0.95), vec3<f32>(1.0, 0.90, 0.72), near);
        let got = warm * l.w * reach * seen * nl;
        light += got;
        let hv = normalize(dir + look);
        let nh = max(dot(n, hv), 0.0);
        let q = nh * nh * (a2 - 1.0) + 1.0;
        shine += got * min(a2 / (q * q), 6.0) * 0.05;
    }
    let col = skin * light + shine * (1.0 - torn);
    return vec4<f32>(col, 1.0);
}
