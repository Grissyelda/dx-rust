// Modern Glass's window panes (glass.rs) with rain on them: beads that gather and let go, and drops running down. Only on
// panes with the open sky on one side (uv_b.x, worked out as the map is built).

import bevy_pbr::render::{
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{alpha_discard, main_pass_post_lighting_processing},
    forward_io::{VertexOutput, FragmentOutput},
    mesh_view_bindings::{globals, view},
};
import dxview::raindrops;

// x how wet, y the light of the place (0..1).
@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> rain: vec4<f32>;

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    var pbr_input = pbr_input_from_standard_material(in, is_front);
    var c = alpha_discard(pbr_input.material.flags, pbr_input.material.alpha_cutoff, pbr_input.material.base_color);
    @if(VERTEX_UVS_B)
    if (rain.x > 0.01 && in.uv_b.x > 0.5) {
        let wp = in.world_position.xyz;
        let foot = length(fwidth(wp));
        let near = 1.0 - smoothstep(0.004, 0.012, foot);
        if (near > 0.0) {
            let n = in.world_normal;
            let p = vec2<f32>(dot(wp.xz, normalize(vec2<f32>(-n.z, n.x) + 1e-5)), -wp.y);
            let wet = rain.x;
            let t = globals.time;
            // A drop runs some metre and a half before the next in its strip.
            let tall = 1.5;
            let strip = floor(p.x / 0.07);
            var d = raindrops::running(vec2<f32>(p.x, fract(p.y / tall + strip * 0.371) * tall) / vec2<f32>(1.0, tall), 0.07, wet * 1.2, t * 1.4);
            if (d.z < 0.5) {
                d = raindrops::beads(p, 0.055, 0.05, wet * 0.38, t);
            }
            if (d.z < 0.5) {
                d = raindrops::beads(p + 0.37, 0.026, 0.08, wet * 0.28, t);
            }
            if (d.z > 0.5) {
                // Upside down in each: the dark ground above, the paler sky below, a speck of a lamp.
                let r2 = dot(d.xy, d.xy);
                let sky = mix(vec3<f32>(0.004, 0.005, 0.007), vec3<f32>(0.10, 0.11, 0.13), smoothstep(-0.6, 0.9, d.y)) * (0.25 + rain.y);
                let at = d.xy - vec2<f32>(-0.28, -0.40);
                let speck = exp(-dot(at, at) * 22.0) * (0.10 + 0.5 * rain.y);
                let a = (1.0 - smoothstep(0.75, 1.0, r2)) * near * (0.35 + 0.4 * r2);
                c = vec4<f32>(mix(c.rgb, sky + speck, a), max(c.a, a));
            }
        }
    }
    var out: FragmentOutput;
    out.color = main_pass_post_lighting_processing(pbr_input, c);
    return out;
}
