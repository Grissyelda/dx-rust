// Display brightness, the way Deus Ex's renderer brightness slider works: a gamma curve on the final image
// (lifts the darks a lot, the brights a little). The screen texture holds linear values.

import bevy_core_pipeline::fullscreen_vertex_shader::FullscreenVertexOutput;

@group(0) @binding(0) var screen_texture: texture_2d<f32>;
@group(0) @binding(1) var texture_sampler: sampler;
struct Settings {
    gamma: f32,
    fog_r: f32,
    fog_g: f32,
    fog_b: f32,
    nv: f32,
    nv_t: f32,
    nv_ir: f32,
    nv_box: f32,
    tm: f32,
    exposure: f32,
    pad0: f32,
    pad1: f32,
    lens: vec4<f32>,
    lens_right: vec4<f32>,
    lens_up: vec4<f32>,
    lens_ahead: vec4<f32>,
}
@group(0) @binding(2) var<uniform> settings: Settings;

fn lum(c: vec3<f32>) -> f32 {
    return dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
}

fn hash(p: vec2<f32>) -> f32 {
    return fract(sin(dot(p, vec2<f32>(12.9898, 78.233))) * 43758.5453);
}

// Modern Vision Augmentation: an image intensifier. The light is amplified many times (the darks come up, anything
// lit blows out), bright lights flare into the tube around them, the picture is green phosphor with grain that
// thickens in the dark, a soft round edge; warm bodies (drawn white-hot by vision.rs) glow.
fn night_vision(uv: vec2<f32>, c: vec3<f32>) -> vec3<f32> {
    // In display terms (what the eye sees), amplified about four times.
    let gain = 4.0 * settings.nv;
    let l = pow(max(lum(c), 0.0), 1.0 / 2.2);
    // Flare: the brightest of a ring of taps around, spilled outward.
    let dims = vec2<f32>(textureDimensions(screen_texture));
    let px = 1.0 / dims.y;
    var flare = 0.0;
    for (var i = 0; i < 12; i++) {
        let a = f32(i) / 12.0 * 6.2831853;
        for (var r = 1; r < 4; r++) {
            let o = vec2<f32>(cos(a), sin(a)) * px * f32(r * r) * 9.0 * vec2<f32>(dims.y / dims.x, 1.0);
            let s = pow(max(lum(textureSampleLevel(screen_texture, texture_sampler, uv + o, 0.0).rgb), 0.0), 1.0 / 2.2) * gain;
            flare += max(s - 1.2, 0.0) / f32(r * r);
        }
    }
    flare = flare / 12.0 * 0.8;
    var v = l * gain;
    // The tube's response: linear in the dark, rolling off into white.
    v = 1.0 - exp(-v * 1.3);
    v += flare;
    // Grain: stronger where it's dark (the tube is working hard), and a faint line structure.
    let n = hash(uv * dims + vec2<f32>(settings.nv_t * 61.0, settings.nv_t * 37.0)) - 0.5;
    v += n * mix(0.22, 0.06, clamp(v, 0.0, 1.0));
    v *= 0.96 + 0.04 * sin(uv.y * dims.y * 1.5);
    // Round tube edge.
    let d = length((uv - 0.5) * vec2<f32>(dims.x / dims.y, 1.0));
    v *= 1.0 - smoothstep(0.55, 0.92, d);
    v = max(v, 0.0);
    // Green phosphor, white where it saturates.
    let g = vec3<f32>(0.18, 1.0, 0.25) * v + vec3<f32>(0.75, 0.45, 0.65) * max(v - 0.85, 0.0) * 2.0;
    // Back to linear for the rest of the pass.
    return pow(clamp(g, vec3<f32>(0.0), vec3<f32>(1.0)), vec3<f32>(2.2));
}

// Filmic: the original's picture untouched up to a knee, then a smooth shoulder (slope 1 at the knee, approaching
// white): light past white rolls off instead of clipping. (A full film curve like ACES also crushes the toe, and
// Deus Ex is mostly toe: its nights went murky.)
fn filmic(x: vec3<f32>) -> vec3<f32> {
    let knee = 0.62;
    let room = 1.0 - knee;
    let over = max(x - knee, vec3(0.0));
    let shoulder = knee + room * (1.0 - exp(-over / room));
    return select(x, shoulder, x > vec3(knee));
}

// AgX (Troy Sobotka), the common polynomial fit of its default contrast, in and out of its own working space.
fn agx(x: vec3<f32>) -> vec3<f32> {
    let inset = mat3x3<f32>(
        vec3<f32>(0.842479062253094, 0.0423282422610123, 0.0423756549057051),
        vec3<f32>(0.0784335999999992, 0.878468636469772, 0.0784336),
        vec3<f32>(0.0792237451477643, 0.0791661274605434, 0.879142973793104));
    let outset = mat3x3<f32>(
        vec3<f32>(1.19687900512017, -0.0528968517574562, -0.0529716355144438),
        vec3<f32>(-0.0980208811401368, 1.15190312990417, -0.0980434501171241),
        vec3<f32>(-0.0990297440797205, -0.0989611768448433, 1.15107367264116));
    let min_ev = -12.47393;
    let max_ev = 4.026069;
    var v = inset * max(x, vec3(1e-10));
    v = clamp(log2(v), vec3(min_ev), vec3(max_ev));
    v = (v - min_ev) / (max_ev - min_ev);
    let v2 = v * v;
    let v4 = v2 * v2;
    var c = 15.5 * v4 * v2 - 40.14 * v4 * v + 31.96 * v4 - 6.868 * v2 * v + 0.4298 * v2 + 0.1191 * v - 0.00232;
    c = outset * c;
    // The fit's output is display-encoded: back to linear for the rest of the pass.
    return pow(clamp(c, vec3(0.0), vec3(1.0)), vec3(2.2));
}

// Colour-Blind Mode (access.rs): what the eye would lose is found by simulating it (Vienot's cone model) and moved into
// the colours it does see (daltonization).
fn daltonize(c: vec3<f32>, mode: f32) -> vec3<f32> {
    let l = dot(c, vec3(17.8824, 43.5161, 4.11935));
    let m = dot(c, vec3(3.45565, 27.1554, 3.86714));
    let s = dot(c, vec3(0.0299566, 0.184309, 1.46709));
    var e = vec3(l, m, s);
    if (mode < 1.5) {
        e.x = 2.02344 * m - 2.52581 * s;
    } else if (mode < 2.5) {
        e.y = 0.494207 * l + 1.24827 * s;
    } else {
        e.z = -0.395913 * l + 0.801109 * m;
    }
    let seen = vec3(
        dot(e, vec3(0.0809444479, -0.130504409, 0.116721066)),
        dot(e, vec3(-0.0102485335, 0.0540193266, -0.113614708)),
        dot(e, vec3(-0.000365296938, -0.00412161469, 0.693511405)));
    let lost = c - seen;
    var add = vec3(0.0, 0.7 * lost.r + lost.g, 0.7 * lost.r + lost.b);
    if (mode > 2.5) {
        add = vec3(lost.r + 0.7 * lost.b, lost.g + 0.7 * lost.b, 0.0);
    }
    return clamp(c + add, vec3(0.0), vec3(1.0));
}

// Film Look (pad1 = how much), in display terms: the darkest tones settle to black instead of grey, shadows lean to a
// cool night and lamplight to amber, and the picture's corners fall off a little. Nothing lit loses detail.
fn film(x: vec3<f32>, uv: vec2<f32>, k: f32) -> vec3<f32> {
    // (A toe: 3% becomes 2.5%, a tenth stays 9.6%, a third gains a hair.)
    var c = 1.03 * x * (x + 0.006) / (x + 0.014);
    let l = dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
    let cool = vec3<f32>(0.93, 1.0, 1.085);
    let warm = vec3<f32>(1.035, 1.0, 0.95);
    // Lamplight is known by its colour as well as its brightness; near white is left alone.
    let amber = clamp((c.r - c.b) * 2.2 + 0.5, 0.0, 1.0);
    let t = smoothstep(0.08, 0.55, l) * amber;
    c *= mix(cool, warm, t);
    c = mix(c, vec3<f32>(l), 0.10 * (1.0 - smoothstep(0.0, 0.25, l)));
    c = mix(vec3<f32>(dot(c, vec3<f32>(0.2126, 0.7152, 0.0722))), c, 1.0 + 0.07 * smoothstep(0.1, 0.4, l));
    let q = (uv - 0.5) * vec2<f32>(1.0, 0.82);
    c *= 1.0 - 0.20 * smoothstep(0.20, 0.85, dot(q, q) * 2.0);
    return clamp(mix(x, c, k), vec3<f32>(0.0), vec3<f32>(1.0));
}

@fragment
fn fragment(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    var uv = in.uv;
    // The water's surface across the lens: every pixel looks through its own spot of the glass, a hand's breadth ahead of
    // the eye; the ones below the surface see through water (bent, tinted), with the water's edge a bright bent line.
    var wet = 0.0;
    var edge = 0.0;
    if (settings.lens.x > 0.5) {
        let q = vec2<f32>(in.uv.x * 2.0 - 1.0, 1.0 - in.uv.y * 2.0);
        let d = settings.lens_ahead.xyz + settings.lens_right.xyz * q.x + settings.lens_up.xyz * q.y;
        let t = settings.lens.z;
        let y = settings.lens.y + d.y * 0.16 + sin(q.x * 5.0 + t * 2.3) * 0.006 + sin(q.x * 13.0 - t * 3.7) * 0.0025;
        wet = 1.0 - smoothstep(-0.003, 0.003, y);
        edge = exp(-y * y / 0.00012);
        uv += vec2<f32>(sin(uv.y * 14.0 + t * 1.4), cos(uv.x * 11.0 + t * 1.1)) * 0.0022 * wet;
        uv.y = clamp(uv.y + edge * 0.045, 0.0, 1.0);
    }
    var c = textureSampleLevel(screen_texture, texture_sampler, uv, 0.0);
    if (settings.lens.x > 0.5) {
        c = vec4<f32>(c.rgb * mix(vec3<f32>(1.0), vec3<f32>(0.62, 0.95, 1.0), wet) * (1.0 + edge * 0.35) + vec3<f32>(0.0015, 0.004, 0.005) * edge, c.a);
    }
    if (settings.nv > 0.0) {
        let inside = settings.nv_box < 0.5 || all(abs(in.uv - 0.5) < vec2<f32>(0.25));
        if (inside) {
            c = vec4<f32>(night_vision(in.uv, c.rgb), c.a);
        }
    }
    var lin = max(c.rgb, vec3(0.0)) * select(settings.exposure, 1.0, settings.exposure <= 0.0);
    if (settings.tm > 1.5) {
        lin = agx(lin);
    } else if (settings.tm > 0.5) {
        lin = filmic(lin);
    }
    let display = pow(lin, vec3(1.0 / 2.2));
    var lifted = pow(display, vec3(1.0 / max(settings.gamma, 0.1)));
    if (settings.pad1 > 0.0 && settings.nv <= 0.0) {
        lifted = film(min(lifted, vec3(1.0)), in.uv, settings.pad1);
    }
    // Unreal adds the view fog (FlashFog / zone ViewFog) to the finished picture.
    var fogged = min(lifted + vec3(settings.fog_r, settings.fog_g, settings.fog_b), vec3(1.0));
    if (settings.pad0 > 0.5) {
        fogged = daltonize(fogged, settings.pad0);
    }
    return vec4(pow(fogged, vec3(2.2)), c.a);
}
