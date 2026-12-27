// DX RUST: lays fog marched at half resolution (half_res.rs) over the full picture.
//
// Ray (i, j) went through pixel (2i, 2j) and stopped at its depth. Each pixel mixes the four rays around it, weighted by
// how near they are and how close their depth is to its own, so fog never spills over the edge of a post or a person.

import bevy_core_pipeline::fullscreen_vertex_shader::FullscreenVertexOutput;

@group(0) @binding(0) var fog: texture_2d<f32>;
@group(0) @binding(1) var depth: texture_depth_2d;

@fragment
fn fragment(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    let p = vec2<i32>(in.position.xy);
    let last = vec2<i32>(textureDimensions(fog)) - 1;
    let base = p / 2;
    let odd = vec2<f32>(p & vec2<i32>(1)) * 0.5;
    let own = textureLoad(depth, p, 0);
    var sum = vec4<f32>(0.0);
    var total = 0.0;
    for (var k = 0; k < 4; k += 1) {
        let o = vec2<i32>(k & 1, k >> 1);
        let q = min(base + o, last);
        let there = textureLoad(depth, q * 2, 0);
        // Reversed, infinite depth is 1 / distance: this is how much further one is than the other, 0..1.
        let apart = abs(there - own) / max(max(there, own), 1e-9);
        let b = mix(1.0 - odd, odd, vec2<f32>(o));
        let w = (b.x * b.y + 0.002) / (0.02 + apart);
        sum += textureLoad(fog, q, 0) * w;
        total += w;
    }
    return sum / total;
}
