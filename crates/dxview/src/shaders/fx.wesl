// Particles (fx.rs): StandardMaterial's unlit fragment, soft against the scene. Where a depth prepass is up (Ambient
// Occlusion or Modern Water, both in the Modern look), a puff fades out as the wall or floor behind it comes near, over
// a distance that goes with its own size (UV_1.x, metres), instead of being cut along a straight line; and it thins out
// right in front of the eye.

import bevy_pbr::render::{
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::main_pass_post_lighting_processing,
    forward_io::{VertexOutput, FragmentOutput},
    view_transformations::depth_ndc_to_view_z,
};
@if(DEPTH_PREPASS)
import bevy_pbr::prepass::utils as prepass_utils;

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    var pbr_input = pbr_input_from_standard_material(in, is_front);
    var c = pbr_input.material.base_color;
    @if(VERTEX_UVS_B)
    let soft = max(in.uv_b.x, 0.0);
    @if(VERTEX_UVS_B)
    if (soft > 0.0) {
        let z = -depth_ndc_to_view_z(in.position.z);
        var k = clamp((z - 0.12) / (soft * 0.8 + 0.05), 0.0, 1.0);
        @if(DEPTH_PREPASS)
        let scene = prepass_utils::prepass_depth(in.position, 0u);
        @if(DEPTH_PREPASS)
        if (scene > 0.0) {
            k = k * clamp((-depth_ndc_to_view_z(scene) - z) / soft, 0.0, 1.0);
        }
        c.a = c.a * k * k * (3.0 - 2.0 * k);
    }
    pbr_input.material.base_color = c;
    var out: FragmentOutput;
    out.color = main_pass_post_lighting_processing(pbr_input, c);
    return out;
}
