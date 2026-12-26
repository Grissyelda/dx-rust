// The picture in the scope (scope.rs), and rain on its front glass: beads that gather and let go, now and then one
// running down, each showing the view upside down and wide as a drop does.

import bevy_pbr::render::forward_io::VertexOutput;
import dxview::raindrops;

struct Lens {
    // rgb the glass's own cast, a how wet it is (0..1).
    tint: vec4<f32>,
    // x the clock.
    now: vec4<f32>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> lens: Lens;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var picture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var picture_sampler: sampler;

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let uv = in.uv;
    var c = textureSampleLevel(picture, picture_sampler, uv, 0.0).rgb;
    let wet = lens.tint.a;
    if (wet > 0.01) {
        let t = lens.now.x;
        var d = raindrops::running(uv, 0.17, wet, t);
        if (d.z < 0.5) {
            d = raindrops::beads(uv, 0.105, 0.045, wet * 0.42, t);
        }
        if (d.z < 0.5) {
            d = raindrops::beads(uv + 0.37, 0.048, 0.07, wet * 0.36, t);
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
