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
    // x: 0 plain, 1 with holes, 2 the frames of his glasses, 3 their lenses.
    kind: vec4<f32>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> h: Holo;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var skin: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var skin_s: sampler;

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
    // Where it is still appearing.
    let edge = exp(-(h.now.z - y) * 26.0) * step(h.now.z, 2.4);
    c += (color * 0.6 + 0.4) * edge * 1.4;
    c = c / (1.0 + 0.35 * max(c.r, max(c.g, c.b)));
    // Its own light mostly; enough body behind it to read over anything.
    return vec4<f32>(c, clamp(0.50 + max(c.r, max(c.g, c.b)) * 0.55, 0.0, 1.0));
}
