// Vertex-lit mesh actors drawn by gpuanim.rs (pawns, animated decorations): StandardMaterial's unlit fragment with
// real-time shadows on top (shadowlight.rs). Their light is in the vertex colour (dx-level's light_part: the summed
// Unreal terms x LIGHT_GAIN, clamped, to linear); where a shadow light's map says the pixel is blocked, that light's
// own term comes off it - its share of the vertex light, never quite to black. The shadow lights' walk is compiled in
// only where they can exist (ACTOR_SPOT_SHADOWS, shadowlight.rs `ActorShadowKey`): it found nothing without them.

import bevy_pbr::render::{
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{alpha_discard, apply_pbr_lighting, main_pass_post_lighting_processing},
    pbr_types::STANDARD_MATERIAL_FLAGS_UNLIT_BIT,
    forward_io::{VertexOutput, FragmentOutput},
};
import dxview::shadow_spots as spot_shadows;

const GAIN: f32 = 4.0;

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    var pbr_input = pbr_input_from_standard_material(in, is_front);
    pbr_input.material.base_color = alpha_discard(pbr_input.material.flags, pbr_input.material.alpha_cutoff, pbr_input.material.base_color);
    var out: FragmentOutput;
    if (pbr_input.material.flags & STANDARD_MATERIAL_FLAGS_UNLIT_BIT) == 0u {
        out.color = apply_pbr_lighting(pbr_input);
    } else {
        out.color = pbr_input.material.base_color;
    }
    @if(ACTOR_SPOT_SHADOWS && VERTEX_COLORS)
    var n = normalize(in.world_normal);
    @if(ACTOR_SPOT_SHADOWS && VERTEX_COLORS)
    if (!is_front) {
        n = -n;
    }
    @if(ACTOR_SPOT_SHADOWS && VERTEX_COLORS)
    let count = spot_shadows::gather(in.world_position, in.position, false);
    @if(ACTOR_SPOT_SHADOWS && VERTEX_COLORS)
    if (count > 0u) {
        let lit = max(in.color.rgb, vec3<f32>(1e-4));
        let g = pow(lit, vec3<f32>(1.0 / 2.2));
        var removed = vec3<f32>(0.0);
        var total = vec3<f32>(0.0);
        for (var i = 0u; i < count; i = i + 1u) {
            let sp = spot_shadows::spots[i];
            let to = sp.pos - in.world_position.xyz;
            let d = length(to);
            let own = sp.colour * (1.0 - d / sp.range) * max(dot(n, to / d), 0.0) * GAIN;
            // (A face turned from the lamp has none of its light to lose.)
            if (max(own.r, max(own.g, own.b)) > 0.002) {
                total += own;
                removed += own * (1.0 - spot_shadows::shadow_of(i, in.world_position, n, in.position));
            }
        }
        let share = min(vec3<f32>(1.0), g / max(total, vec3<f32>(1e-4)));
        let left = max(g - removed * share * 0.85, g * 0.15);
        out.color = vec4<f32>(out.color.rgb * pow(left / g, vec3<f32>(2.2)), out.color.a);
    }
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
    return out;
}
