// An inventory item's model in its slot (items_view.rs): its own skin under a lamp from above and to the left (as the
// original's pictures are lit), a cooler one from behind, and a glint.

import bevy_pbr::render::{
    forward_io::VertexOutput,
    mesh_view_bindings::view,
};

struct Item {
    tint: vec4<f32>,
    // x: mirrors its surroundings, y: glows, z: gloss, w: under the cursor.
    look: vec4<f32>,
    // x: 0 solid, 1 with holes, 2 light, 3 shade.
    kind: vec4<f32>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> m: Item;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var skin: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var skin_s: sampler;

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
    var n = normalize(in.world_normal);
    // (The camera looks along -z; a model's sheets are seen from both sides.)
    if (n.z < 0.0) {
        n = -n;
    }
    var uv = in.uv;
    if (m.look.x > 0.5) {
        uv = vec2<f32>(n.x, -n.y) * 0.5 + 0.5;
    }
    let tex = textureSample(skin, skin_s, uv);
    if (m.kind.x > 0.5 && m.kind.x < 1.5 && tex.a < 0.5) {
        discard;
    }
    let key = normalize(vec3<f32>(-0.45, 0.70, 0.62));
    let back = normalize(vec3<f32>(0.75, 0.15, -0.35));
    let half = normalize(key + vec3<f32>(0.0, 0.0, 1.0));
    let k = max(dot(n, key), 0.0);
    let rim = pow(1.0 - n.z, 3.0);
    let lamp = vec3<f32>(1.0, 0.96, 0.90) * (0.42 + 0.24 * n.z + 1.05 * k) + vec3<f32>(0.35, 0.50, 0.75) * (0.30 * max(dot(n, back), 0.0) + 0.45 * rim);
    var c = tex.rgb * mix(lamp, vec3<f32>(1.25), m.look.y);
    c += vec3<f32>(1.0, 0.97, 0.90) * m.look.z * (0.22 * pow(max(dot(n, half), 0.0), 38.0) + 0.05 * rim) * (1.0 - m.look.y);
    c *= m.tint.rgb * (1.0 + 0.28 * m.look.w);
    let a = m.tint.a;
if (m.kind.x > 2.5) {
        // (Darkens what is behind it.)
        return vec4<f32>(mix(vec3<f32>(1.0), tex.rgb, a), 1.0);
    }
    // (Light only: added to what is behind.)
    return vec4<f32>(c * a, select(a, 0.0, m.kind.x > 1.5));
}
