// Harbour Life (harbour.rs): lamps, beams and wakes out on the water, all of it light added to the picture.
// uv: across -1..1 and along; uv_b.x what it is: 0 a lamp's glow, 1 a beam, 2 foam (uv_b.y how far astern, 0..1).

import bevy_pbr::render::{
    forward_io::VertexOutput,
    mesh_view_bindings::globals,
};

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

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    var a = 0.0;
    if (in.uv_b.x < 0.5) {
        let r = length(in.uv);
        let edge = 1.0 - smoothstep(0.7, 1.0, r);
        a = (exp(-r * r * 9.0) + 0.16 * exp(-r * r * 2.4)) * edge;
    } else if (in.uv_b.x < 1.5) {
        // Even through its width, soft at the sides, thinning along its length as it widens.
        let side = 1.0 - smoothstep(0.35, 1.0, abs(in.uv.x));
        let wide = mix(in.uv_b.y, 1.0, in.uv.y);
        a = side * pow(1.0 - in.uv.y, 1.3) * (0.35 + 0.65 * min(1.0, 0.22 / wide));
    } else {
        let side = 1.0 - smoothstep(0.3, 1.0, abs(in.uv.x));
        let p = in.world_position.xz;
        let churn = noise2(p * 0.9 + globals.time * 0.15) * 0.6 + noise2(p * 2.7) * 0.4;
        let old = 1.0 - in.uv_b.y;
        a = side * smoothstep(0.75 - 0.55 * old, 1.0 - 0.35 * old, churn + 0.12) * old * old;
    }
    // (Added light: the picture's alpha stays as it is.)
    return vec4<f32>(in.color.rgb * a, 0.0);
}
