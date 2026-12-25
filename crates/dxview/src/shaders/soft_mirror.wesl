// The water's reflection, filtered (softmirror.rs): the reflection camera's picture copied into a mipmapped image.
// COPY: the first level; otherwise each level from the one above it. The waves read the level that fits how much of the
// picture one pixel of theirs mirrors.

import bevy_core_pipeline::fullscreen_vertex_shader::FullscreenVertexOutput;

@group(0) @binding(0) var src: texture_2d<f32>;
@group(0) @binding(1) var smp: sampler;

@fragment
fn fragment(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    @if(COPY)
    {
        // Windows and lamps are far brighter than the camera's picture can hold: the waves mirror them as they are.
        // Here and not in the water: averaged first and brightened after, the smallest lights came and went.
        let c = max(textureSampleLevel(src, smp, in.uv, 0.0).rgb, vec3<f32>(0.0));
        let shine = dot(c, vec3<f32>(0.3, 0.6, 0.1));
        return vec4<f32>(c * (1.0 + 3.0 * smoothstep(0.02, 0.35, shine)), 1.0);
    }
    @if(!COPY)
    {
        // Thirteen taps over a 4x4 block of the level above (Jimenez 2014): a plain 2x2 average still crawls when
        // the picture moves by less than a texel.
        let d = 1.0 / vec2<f32>(textureDimensions(src));
        var c = textureSampleLevel(src, smp, in.uv, 0.0).rgb * 0.125;
        for (var y = -1; y <= 1; y += 2) {
            for (var x = -1; x <= 1; x += 2) {
                let o = vec2<f32>(f32(x), f32(y)) * d;
                c += textureSampleLevel(src, smp, in.uv + o, 0.0).rgb * 0.125;
                c += textureSampleLevel(src, smp, in.uv + o * 2.0, 0.0).rgb * 0.03125;
            }
        }
        for (var k = -1; k <= 1; k += 2) {
            c += textureSampleLevel(src, smp, in.uv + vec2<f32>(f32(k) * 2.0 * d.x, 0.0), 0.0).rgb * 0.0625;
            c += textureSampleLevel(src, smp, in.uv + vec2<f32>(0.0, f32(k) * 2.0 * d.y), 0.0).rgb * 0.0625;
        }
        return vec4<f32>(c, 1.0);
    }
}
