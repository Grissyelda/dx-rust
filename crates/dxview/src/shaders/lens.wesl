// The picture in the scope (scope.rs), and rain on its front glass: beads that gather and let go, now and then one
// running down, each showing the view upside down and wide as a drop does.

import bevy_pbr::render::forward_io::VertexOutput;

struct Lens {
    // rgb the glass's own cast, a how wet it is (0..1).
    tint: vec4<f32>,
    // x the clock.
    now: vec4<f32>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> lens: Lens;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var picture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var picture_sampler: sampler;

fn hash2(c: vec2<f32>) -> vec3<f32> {
    var q = fract(vec3<f32>(c.xyx) * vec3<f32>(0.1031, 0.1030, 0.0973));
    q += dot(q, q.yxz + 33.33);
    return fract((q.xxy + q.yzz) * q.zyx);
}

// The drop over this spot, if any: xy from its middle (in its radii), z = 1 where there is one, w its radius.
fn beads(uv: vec2<f32>, size: f32, rate: f32, much: f32, t: f32) -> vec4<f32> {
    let q = uv / size;
    let c = floor(q);
    let h = hash2(c + size * 311.0);
    let life = t * rate + h.z * 9.0;
    let turn = floor(life);
    let k = hash2(c + turn * 17.0 + 5.0);
    if (k.z > much) {
        return vec4<f32>(0.0);
    }
    let age = fract(life);
    let r = (0.13 + 0.20 * k.x * k.x) * smoothstep(0.0, 0.12, age) * (1.0 - smoothstep(0.9, 1.0, age));
    let d = fract(q) - (0.5 + (k.xy - 0.5) * 0.3);
    // (Hanging a little: fuller at the bottom.)
    let e = vec2<f32>(d.x, d.y * select(0.80, 1.0, d.y > 0.0)) / max(r, 1e-3);
    return select(vec4<f32>(0.0), vec4<f32>(e, 1.0, r * size), dot(e, e) < 1.0);
}

fn running(uv: vec2<f32>, much: f32, t: f32) -> vec4<f32> {
    let wide = 0.17;
    let col = floor(uv.x / wide);
    let h = hash2(vec2<f32>(col, 71.0));
    let go = t * (0.10 + 0.08 * h.x) + h.y * 5.0;
    let k = hash2(vec2<f32>(col, floor(go)));
    if (k.z > much * 0.6) {
        return vec4<f32>(0.0);
    }
    // It sticks, gives, and sticks again.
    let f = fract(go);
    let y = -0.1 + 1.25 * (f + 0.05 * sin(f * 31.0));
    let x = (col + 0.3 + 0.4 * k.x) * wide + 0.006 * sin(y * 40.0 + k.y * 6.0);
    let r = 0.013 + 0.007 * k.y;
    let e = (uv - vec2<f32>(x, y)) / vec2<f32>(r, r * 1.35);
    return select(vec4<f32>(0.0), vec4<f32>(e, 1.0, r), dot(e, e) < 1.0);
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let uv = in.uv;
    var c = textureSampleLevel(picture, picture_sampler, uv, 0.0).rgb;
    let wet = lens.tint.a;
    if (wet > 0.01) {
        let t = lens.now.x;
        var d = running(uv, wet, t);
        if (d.z < 0.5) {
            d = beads(uv, 0.105, 0.045, wet * 0.42, t);
        }
        if (d.z < 0.5) {
            d = beads(uv + 0.37, 0.048, 0.07, wet * 0.36, t);
        }
        if (d.z > 0.5) {
            let r2 = dot(d.xy, d.xy);
            let see = clamp(uv - d.xy * (0.10 + d.w * 5.0) * (0.4 + 0.6 * r2), vec2<f32>(0.02), vec2<f32>(0.98));
            let through = textureSampleLevel(picture, picture_sampler, see, 0.0).rgb;
            // Dark toward its rim, a speck of light at the top.
            let rim = 1.0 - 0.55 * smoothstep(0.45, 1.0, r2);
            let speck = exp(-dot(d.xy - vec2<f32>(-0.30, -0.42), d.xy - vec2<f32>(-0.30, -0.42)) * 26.0);
            let body = through * rim + (through + 0.02) * speck * 0.8;
            c = mix(body, c, smoothstep(0.80, 1.0, r2));
        }
    }
    return vec4<f32>(c * lens.tint.rgb, 1.0);
}
