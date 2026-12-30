// JC drawn in light (holo.rs): the body on the medkit's screen. Each part has its own colour (its health), his own textures
// showing through it; the one pointed at swells, and treatment runs through it as a bright band.
// Vertex colour: r its two parts (first + 8 x second), g how far along the first (0 at the body's end of it, 1 at its tip),
// b how much of it is the second's: the line between them runs where that is half.

import bevy_pbr::render::{
    forward_io::VertexOutput,
    mesh_view_bindings::view,
};

struct Holo {
    // rgb: a part's colour, a: how far treatment has run (0..1, over 1 = none).
    part: array<vec4<f32>, 6>,
    // x: seconds, y: the part pointed at (-1 none), z: how far up it has appeared (metres), w: how strongly it's pointed at.
    now: vec4<f32>,
    // x: 0 plain, 1 with holes, 2 the frames of his glasses, 3 their lenses; y: scales under the skin.
    kind: vec4<f32>,
    // x: poisoned, y: drunk, z: on fire, w: the heartbeat now.
    state: vec4<f32>,
    heart: vec4<f32>,
    // Wounds: a point inside and the size; the way out and kind (0 hole, 1 burn, 2 bruise) + 8 x part.
    mark: array<vec4<f32>, 10>,
    mark_to: array<vec4<f32>, 10>,
    // Lights inside him: place, radius; colour.
    glow: array<vec4<f32>, 8>,
    glow_colour: array<vec4<f32>, 8>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> h: Holo;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var skin: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var skin_s: sampler;

fn hash2(p: vec2<f32>) -> f32 {
    let q = fract(p * vec2<f32>(0.1031, 0.1030));
    let d = q + dot(q, q.yx + 33.33);
    return fract((d.x + d.y) * d.x);
}
fn noise2(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    return mix(mix(hash2(i), hash2(i + vec2<f32>(1.0, 0.0)), u.x), mix(hash2(i + vec2<f32>(0.0, 1.0)), hash2(i + 1.0), u.x), u.y);
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let both = i32(in.color.r + 0.5);
    let i = select(both % 8, both / 8, in.color.b > 0.5);
    // A dark hairline between parts.
    let line = smoothstep(0.0, 1.0, abs(in.color.b - 0.5) / max(fwidth(in.color.b) * 1.6, 1e-4));
    // How light his own picture is there (as the eye takes it).
    let tex = textureSample(skin, skin_s, in.uv);
    let kind = h.kind.x;
    if ((kind > 0.5 && kind < 1.5 && tex.a < 0.5) || (kind > 1.5 && kind < 2.5 && tex.g > 0.16)) {
        discard;
    }
    let light = pow(clamp(dot(tex.rgb, vec3<f32>(0.30, 0.59, 0.11)), 0.0, 1.0), 1.0 / 2.2);
    let y = in.world_position.y - floor(in.world_position.y / 100.0 + 0.5) * 100.0;
    if (y > h.now.z) {
        discard;
    }
    let t = h.now.x;
    let v = normalize(view.world_position.xyz - in.world_position.xyz);
    var n = normalize(in.world_normal);
    n = select(-n, n, dot(n, v) >= 0.0);
    let facing = clamp(dot(n, v), 0.0, 1.0);
    let rim = pow(1.0 - facing, 2.2);
    let key = 0.5 + 0.5 * dot(n, normalize(vec3<f32>(-0.4, 0.7, 0.6)));
    // (A little paler than the flat colours of the original's figure.)
    let color = mix(h.part[i].rgb, vec3<f32>(dot(h.part[i].rgb, vec3<f32>(0.4, 0.4, 0.4))), 0.22) * vec3<f32>(1.0, 0.92, 1.0);
    // Fine lines drifting down it, no finer than a pixel can hold.
    let w = fwidth(y) * 260.0;
    let lines = mix(0.5 + 0.5 * sin(y * 260.0 + t * 2.0), 0.5, smoothstep(1.2, 3.0, w));
    // A brighter sweep down the whole of it now and then.
    let sweep = exp(-pow((fract(t * 0.16) * 2.6 - 0.3 - (1.9 - y)) * 9.0, 2.0));
    var glow = (0.05 + 1.05 * light * light) * (0.35 + 0.65 * key) + 0.85 * rim + 0.10 * sweep;
    if (kind > 1.5) {
        // His shades: dark, with a glint.
        glow = select(0.03, 0.02 + 0.9 * light * light, kind > 2.5) + 0.25 * rim;
    }
    glow *= (0.80 + 0.20 * lines) * (0.45 + 0.55 * line);
    let me = select(0.0, h.now.w, abs(f32(i) - h.now.y) < 0.5);
    glow *= 1.0 + me * (0.55 + 0.20 * sin(t * 6.0));
    var c = mix(color, color * 0.4 + tex.rgb * 1.2, 0.25 * step(kind, 1.5)) * glow + vec3<f32>(1.0) * me * rim * 0.25;
    // A useless limb flutters.
    let dead = step(h.part[i].g + h.part[i].b, 0.05);
    c *= 1.0 - dead * 0.35 * step(0.6, fract(sin(floor(t * 11.0)) * 437.58));
    // Treatment: a white band running out along the part, and all of it bright for a moment.
    let run = h.part[i].a;
    if (run < 1.0) {
        let d = (in.color.g - run * 1.3 + 0.12) * 7.0;
        c += vec3<f32>(0.75, 1.0, 0.85) * (exp(-d * d) * 1.5 + 0.35 * (1.0 - run));
    }
    // Around him, up him: for the patches of what ails him.
    let own = in.world_position.xyz - vec3<f32>(floor(in.world_position.x / 30.0 + 0.5) * 30.0, 0.0, 0.0);
    let round = vec2<f32>(own.x * 4.0 + own.z * 3.0, y * 4.0);
    // Poison: violet veins creeping through him.
    if (h.state.x > 0.01) {
        let warp = vec2<f32>(noise2(round * 2.0 + t * 0.10), noise2(round * 2.0 + vec2<f32>(9.0, -t * 0.12))) * 1.4;
        let a = noise2(round * 2.2 + warp) - 0.5;
        let b = noise2(round * 5.0 + warp * 1.7 + 5.0) - 0.5;
        // (Branching fine lines, thick in some places and none in others, the places moving.)
        let there = smoothstep(0.30, 0.70, noise2(round * 0.9 + vec2<f32>(2.0, -t * 0.16)));
        let vein = (exp(-abs(a) * 60.0) + 0.55 * exp(-abs(b) * 38.0)) * there + 0.16 * there;
        let sick = 0.55 + 0.45 * sin(t * 1.7);
        c = mix(c, c * vec3<f32>(0.72, 0.55, 0.85), h.state.x * 0.6) + vec3<f32>(0.42, 0.05, 0.75) * vein * h.state.x * (0.45 + 0.35 * sick);
    }
    // Drink: warm, and out of step with itself.
    if (h.state.y > 0.01) {
        let swim = 0.5 + 0.5 * sin(y * 9.0 - t * 1.3 + sin(own.x * 7.0 + t) * 1.5);
        c = mix(c, vec3<f32>(1.0, 0.62, 0.18) * (glow * 0.8 + 0.05), h.state.y * (0.25 + 0.35 * swim));
    }
    // Fire: licking up from below.
    if (h.state.z > 0.01) {
        let u = own.x * 9.0 + own.z * 6.0;
        let bend = (noise2(vec2<f32>(u * 0.7, y * 5.0 - t * 2.2)) - 0.5) * 2.2;
        let f = noise2(vec2<f32>(u * 1.6 + bend, y * 6.0 - t * 3.6)) * 0.50
            + noise2(vec2<f32>(u * 3.6 + bend * 1.6, y * 13.0 - t * 6.0)) * 0.32
            + noise2(vec2<f32>(u * 8.0 + bend * 2.0, y * 26.0 - t * 9.0)) * 0.18;
        // (Tongues: hot at the root, torn at the tip.)
        let lick = clamp((f - 0.40 - 0.05 * y) / 0.34, 0.0, 1.0);
        let heat = lick * lick;
        let flame = vec3<f32>(1.0, 0.07, 0.0) * lick * 0.45 + vec3<f32>(1.0, 0.26, 0.015) * heat * 0.75 + vec3<f32>(1.0, 0.62, 0.16) * heat * heat * heat * 0.7;
        c = mix(c, c * 0.45, h.state.z) + flame * h.state.z * (0.85 + 0.15 * sin(t * 13.0));
    }
    // His heart, and the beat running out from it.
    let to_heart = length(in.world_position.xyz - h.heart.xyz);
    c += color * h.state.w * 0.38 * exp(-to_heart * 2.6) + vec3<f32>(1.0, 0.25, 0.20) * h.state.w * 0.30 * exp(-to_heart * to_heart * 60.0);
    // Scales under the skin.
    if (h.kind.y > 0.01) {
        // (Six-sided plates in a mesh, seen where a slow light passes over them.)
        let g = vec2<f32>(own.x + own.z * 0.6, y) * 30.0;
        let k = vec2<f32>(1.0, 1.7320508);
        let ha = (fract(g / k) - 0.5) * k;
        let hb = (fract(g / k + 0.5) - 0.5) * k;
        let c6 = abs(select(hb, ha, dot(ha, ha) < dot(hb, hb)));
        let rim6 = max(c6.x, dot(c6, vec2<f32>(0.5, 0.8660254)));
        let soft = max(fwidth(g.y), 0.02);
        let edge = smoothstep(0.44 - soft, 0.50, rim6) * (1.0 - smoothstep(0.35, 0.9, soft)) * (0.35 + 0.65 * facing);
        let wave = smoothstep(0.35, 0.75, noise2(round * 0.8 + vec2<f32>(t * 0.12, -t * 0.35)));
        let lit = select(vec3<f32>(0.85, 0.62, 0.10), vec3<f32>(0.15, 1.0, 0.30), h.kind.y > 0.75);
        c += lit * (edge * 0.42 + 0.03) * mix(0.25 + 0.55 * wave, 0.35 + 1.3 * wave, step(0.75, h.kind.y));
    }
    // Lights inside him, seen through him.
    for (var k = 0; k < 8; k++) {
        let r = h.glow[k].w;
        if (r > 0.0) {
            let d = length(cross(h.glow[k].xyz - view.world_position.xyz, v)) / r;
            c += h.glow_colour[k].rgb * (exp(-d * d) + 0.35 * exp(-d * d * 14.0) + 0.10 * exp(-d * 1.2));
        }
    }
    // Wounds.
    for (var k = 0; k < 10; k++) {
        let size = h.mark[k].w;
        if (size <= 0.0) {
            continue;
        }
        let tag = i32(h.mark_to[k].w + 0.5);
        if (tag / 8 != i) {
            continue;
        }
        let q = in.world_position.xyz - h.mark[k].xyz;
        let out = dot(q, h.mark_to[k].xyz);
        if (out < 0.0) {
            continue;
        }
        let side = q - h.mark_to[k].xyz * out;
        let rough = 0.75 + 0.5 * noise2(side.xy * 60.0 + side.z * 40.0 + f32(k) * 7.0);
        let d = length(side) / (size * rough);
        let throb = 0.75 + 0.25 * h.state.w;
        switch tag % 8 {
            case 0: {
                // A dark hole in a hot ring, the flesh round it red.
                c = mix(c, vec3<f32>(0.55, 0.03, 0.02) * throb, 0.75 * exp(-d * d * 0.35));
                c += vec3<f32>(1.0, 0.30, 0.18) * exp(-pow((d - 0.75) * 3.2, 2.0)) * throb;
                c *= 1.0 - 0.92 * smoothstep(0.62, 0.30, d);
            }
            case 1: {
                // Charred, embers in it.
                let in_it = smoothstep(1.05, 0.55, d);
                let ember = smoothstep(0.62, 0.85, noise2(side.xy * 110.0 + side.z * 90.0 + vec2<f32>(0.0, t * 0.35)));
                c = mix(c, vec3<f32>(0.035, 0.020, 0.016), 0.88 * in_it) + vec3<f32>(1.0, 0.34, 0.06) * ember * in_it * 0.8;
                c += vec3<f32>(0.9, 0.30, 0.08) * exp(-pow((d - 1.0) * 5.0, 2.0)) * 0.35;
            }
            default: {
                c = mix(c, vec3<f32>(0.20, 0.05, 0.30) * (0.6 + light), 0.65 * exp(-d * d * 1.6));
            }
        }
    }
    // Where it is still appearing.
    let edge = exp(-(h.now.z - y) * 26.0) * step(h.now.z, 2.4);
    c += (color * 0.6 + 0.4) * edge * 1.4;
    c = c / (1.0 + 0.35 * max(c.r, max(c.g, c.b)));
    // Its own light mostly; enough body behind it to read over anything.
    return vec4<f32>(c, clamp(0.50 + max(c.r, max(c.g, c.b)) * 0.55, 0.0, 1.0));
}
