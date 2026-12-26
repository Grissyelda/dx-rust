// Raindrops on glass, for whatever has some: the scope (lens.wesl) and window panes (wet_pane.wesl). Each answers for one
// spot: xy how far from a drop's middle (in its radii), z = 1 where there is one, w its radius.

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

// One running down a strip `wide` across, over a height of 1.
fn running(uv: vec2<f32>, wide: f32, much: f32, t: f32) -> vec4<f32> {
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
    let x = (col + 0.3 + 0.4 * k.x) * wide + wide * 0.035 * sin(y * 40.0 + k.y * 6.0);
    let r = wide * (0.076 + 0.041 * k.y);
    let e = (uv - vec2<f32>(x, y)) / vec2<f32>(r, r * 1.35);
    return select(vec4<f32>(0.0), vec4<f32>(e, 1.0, r), dot(e, e) < 1.0);
}

