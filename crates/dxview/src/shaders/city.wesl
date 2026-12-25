// The city beyond the map (city.rs): towers a mile or two out across the water, at night. Each wall knows its own metres
// (uv: along, height over the street) and its building (uv_b: seed, kind; colour: the stone's tint, alpha = height / 1000), and
// the lights are worked out here, never finer than the picture can show: where windows are smaller than a couple of pixels
// they gather into bigger patches of light, so nothing sparkles or crawls.

import bevy_pbr::render::{
    forward_io::VertexOutput,
    mesh_view_bindings::{view, globals},
};

struct CityParams {
    // x: the street's height (world y), y: how thick the air is (1 / metres), z: lightning now, w: how bright the lights are.
    a: vec4<f32>,
    // The haze's colour, lit from below by the city.
    haze: vec4<f32>,
    // To the moon, and its strength.
    moon: vec4<f32>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> p: CityParams;

fn hash1(x: f32) -> f32 {
    return fract(sin(x * 91.3458) * 47453.5453);
}
fn hash3(q: vec3<f32>) -> f32 {
    var h = fract(q * vec3<f32>(0.1031, 0.1030, 0.0973));
    h += dot(h, h.yzx + 33.33);
    return fract((h.x + h.y) * h.z);
}

fn vnoise1(x: f32) -> f32 {
    let i = floor(x);
    let f = fract(x);
    return mix(hash1(i), hash1(i + 1.0), f * f * (3.0 - 2.0 * f));
}

// How much of a stripe lo..hi (repeating every 1) a pixel w wide centred on x covers.
fn stripe(x: f32, w: f32, lo: f32, hi: f32) -> f32 {
    let ww = max(w, 0.02);
    let a = x - ww * 0.5;
    let b = x + ww * 0.5;
    let fa = floor(a) * (hi - lo) + clamp(fract(a) - lo, 0.0, hi - lo);
    let fb = floor(b) * (hi - lo) + clamp(fract(b) - lo, 0.0, hi - lo);
    return clamp((fb - fa) / ww, 0.0, 1.0);
}

// The colour of one lamp-lit room.
fn room(h: f32, cool: f32) -> vec3<f32> {
    let warm = mix(vec3<f32>(1.0, 0.50, 0.17), vec3<f32>(1.0, 0.74, 0.42), fract(h * 7.31));
    let white = mix(vec3<f32>(1.0, 0.92, 0.78), vec3<f32>(0.70, 0.86, 1.0), fract(h * 3.77));
    return select(warm, white, fract(h * 13.7) < cool);
}

// The windows of a wall at one size of patch (`s` windows across and floors high).
fn windows(uv: vec2<f32>, foot: vec2<f32>, bay: vec2<f32>, s: f32, seed: f32, lit: f32, cool: f32) -> vec3<f32> {
    let q = uv / (bay * s);
    let cell = floor(q);
    let h = hash3(vec3<f32>(cell, seed * 917.0 + s));
    // Whole floors at work, and floors gone dark.
    let floor_h = hash3(vec3<f32>(floor(uv.y / bay.y / max(s, 2.0)), seed * 311.0, 5.0));
    let share = clamp(lit * (0.45 + 1.3 * floor_h * floor_h), 0.0, 0.92);
    // One window is on or off; a patch of many is something in between.
    let many = 1.0 - 1.0 / sqrt(s);
    let on = mix(select(0.0, 1.0, h < share), clamp(share * (0.35 + 1.5 * hash1(h * 31.0)), 0.0, 1.0), many);
    let glass = stripe(q.x, foot.x / (bay.x * s), 0.5 - 0.31 * mix(1.0, 1.45, many), 0.5 + 0.31 * mix(1.0, 1.45, many))
        * stripe(q.y, foot.y / (bay.y * s), 0.5 - 0.27 * mix(1.0, 1.6, many), 0.5 + 0.27 * mix(1.0, 1.6, many));
    let strength = 0.35 + 1.1 * hash1(h * 57.0 + 0.3);
    return room(hash1(h * 23.0 + seed), cool) * on * glass * mix(strength, 0.75, many);
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let uv = in.uv;
    let foot = max(vec2<f32>(fwidth(uv.x), fwidth(uv.y)), vec2<f32>(1e-3));
    let seed = in.uv_b.x;
    let kind = i32(in.uv_b.y + 0.5);
    let tint = in.color.rgb;
    let tall = in.color.a * 1000.0;
    if (kind == 7) {
        // The city's light caught in the smoke over it: amber at the roofs, gone some way up; drifting banks of it.
        let up = clamp(uv.y, 0.0, 1.0);
        // (Whole turns of the horizon, so it meets itself.)
        let bank = 0.72 + 0.20 * sin(uv.x * 9.0 + globals.time * 0.011) + 0.13 * sin(uv.x * 23.0 - globals.time * 0.017 + up * 3.0);
        let fall = pow(1.0 - up, 3.0) * smoothstep(0.0, 0.04, up);
        let c = mix(vec3<f32>(0.030, 0.021, 0.019), vec3<f32>(0.078, 0.038, 0.014), pow(1.0 - up, 5.0));
        return vec4<f32>(c * fall * bank * tint.r * tint.r * (1.0 - 0.45 * clamp(p.a.w - 1.0, 0.0, 1.0)), 0.0);
    }
    if (kind == 8) {
        // A searchlight swinging slowly over the roofs.
        let lean = 0.55 * sin(globals.time * 0.07 + seed * 40.0) + 0.18 * sin(globals.time * 0.19 + seed * 9.0);
        let wide = 0.006 + 0.028 * uv.y;
        let off = (uv.x - lean * uv.y) / wide;
        return vec4<f32>(vec3<f32>(0.62, 0.74, 1.0) * exp(-off * off) * pow(1.0 - uv.y, 1.6) * smoothstep(0.0, 0.03, uv.y) * 0.05, 0.0);
    }
    let n = normalize(in.world_normal);
    let away = in.world_position.xyz - view.world_position.xyz;
    let dist = length(away);
    let t = globals.time;
    let h1 = hash1(seed + 0.11);
    let h2 = hash1(seed + 0.37);
    let h3 = hash1(seed + 0.71);

    // ---- the stone: moonlight, and the streets' sodium glow climbing the lower floors
    let moon = max(dot(n, normalize(p.moon.xyz)), 0.0) * p.moon.w;
    var col = tint * (vec3<f32>(0.0085, 0.0090, 0.0125) + vec3<f32>(0.009, 0.011, 0.016) * moon);
    // (Squares, avenues and terminals burn brighter than the blocks between them.)
    let along = atan2(in.world_position.z, in.world_position.x) * 60.0;
    let busy = 0.25 + 1.5 * pow(vnoise1(along), 3.0) + 0.5 * pow(vnoise1(along * 4.3 + 7.0), 3.0);
    let street = exp(-max(uv.y, 0.0) / mix(9.0, 24.0, h2));
    col += tint * vec3<f32>(0.62, 0.27, 0.075) * street * busy * 0.55;

    if (kind == 0 || kind == 2) {
        // ---- windows
        let bay = vec2<f32>(mix(2.8, 4.6, h1), mix(3.4, 4.3, h2));
        let need = max(max(foot.x * 2.8 / bay.x, foot.y * 2.8 / bay.y), 1.0);
        let level = log2(need);
        let k = floor(level);
        let s = exp2(k);
        // One in five stands nearly dark; a few work the whole night. Fewer lights the higher up.
        var lit = select(0.07 + 0.36 * h3 * h3, 0.025, hash1(seed + 0.93) < 0.2) * p.a.w;
        lit *= mix(1.25, 0.75, clamp(uv.y / max(tall, 1.0), 0.0, 1.0));
        // Offices are cooler and whiter, homes warm.
        let cool = select(0.10, 0.50, h1 > 0.70);
        let e = mix(windows(uv, foot, bay, s, seed, lit, cool), windows(uv, foot, bay, s * 2.0, seed, lit, cool), smoothstep(0.35, 1.0, level - k));
        col += e * mix(1.0, 2.2, hash1(seed + 0.52)) * mix(vec3<f32>(1.0), tint * 1.6, 0.35);
        // Ribs up the taller fronts catch a little of it.
        col *= 0.88 + 0.12 * stripe(uv.x / (bay.x * 4.0), foot.x / (bay.x * 4.0), 0.12, 0.88);
    }
    if (kind == 0 && tall > 110.0 && h2 > 0.93) {
        // One of the new glass ones: lit in cold bands from within.
        let band = stripe(uv.y / 13.0, foot.y / 13.0, 0.10, 0.62) * (0.5 + 0.5 * hash1(floor(uv.y / 13.0) + seed * 50.0));
        col += vec3<f32>(0.03, 0.17, 0.24) * band * (0.35 + 0.65 * clamp(uv.y / tall, 0.0, 1.0));
    }
    if (kind == 6) {
        // Lamps under the eaves wash the whole front; tall windows, nearly all lit.
        let glass = stripe(uv.x / 6.5, foot.x / 6.5, 0.18, 0.82) * stripe(uv.y / 6.0, foot.y / 6.0, 0.22, 0.80);
        let warm = mix(vec3<f32>(1.0, 0.50, 0.16), vec3<f32>(1.0, 0.76, 0.42), h1);
        let on = 0.35 + 0.65 * step(0.25, hash1(floor(uv.x / 26.0) + seed * 71.0));
        col += warm * (0.10 + 0.62 * glass * on) * mix(0.45, 1.3, h3) * smoothstep(-2.0, 1.0, uv.y);
    }
    if (kind == 2) {
        // ---- a floodlit crown: strongest at its foot, in the building's own colour
        let up = clamp(1.0 - (tall - uv.y) / max(tall * 0.14, 8.0), 0.0, 1.0);
        var flood = vec3<f32>(1.0, 0.60, 0.24);
        if (h2 > 0.88) { flood = vec3<f32>(0.35, 0.55, 1.0); }
        else if (h2 > 0.84) { flood = vec3<f32>(0.40, 1.0, 0.62); }
        else if (h2 > 0.66) { flood = vec3<f32>(1.0, 0.93, 0.82); }
        let ribs = 0.55 + 0.45 * stripe(uv.x / 5.0, foot.x / 5.0, 0.25, 0.85);
        col += flood * mix(0.30, 0.02, sqrt(up)) * ribs * (0.45 + 0.55 * max(dot(n, normalize(vec3<f32>(-away.x, 0.0, -away.z))), 0.0));
    }
    if (kind == 3) {
        // Masts and plant rooms: against the sky only.
        col = vec3<f32>(0.010, 0.010, 0.013);
    }
    if (kind == 4) {
        // An aircraft light: a slow red swell, each in its own time.
        let beat = pow(0.5 + 0.5 * sin(t * mix(1.6, 2.6, h1) + h2 * 40.0), 6.0);
        col = vec3<f32>(1.0, 0.05, 0.03) * (0.12 + 1.9 * beat);
    }
    if (kind == 5) {
        // ---- the waterfront: a dark quay, lamps along it, and traffic
        col = vec3<f32>(0.010, 0.009, 0.010) + vec3<f32>(0.42, 0.20, 0.06) * exp(-abs(uv.y - 5.0) / 5.0) * 0.22 * busy;
        let r = max(max(foot.x, foot.y) * 0.8, 1.3);
        let keep = (1.3 / r) * (1.3 / r);
        // Lamps, no two alike; some out.
        let lx = uv.x / 27.0 + 0.3 * vnoise1(uv.x / 60.0);
        let li = floor(lx);
        let ld = vec2<f32>((fract(lx) - 0.5) * 27.0, uv.y - 5.2);
        let lamp = exp(-dot(ld, ld) / (r * r)) * keep * (0.4 + hash1(li + 0.5)) * step(0.35, hash1(li + 3.5));
        col += mix(vec3<f32>(1.0, 0.58, 0.24), vec3<f32>(0.95, 0.95, 1.0), step(0.8, hash1(li + 9.5))) * lamp * 2.6 * (0.4 + 0.6 * busy);
        // Headlamps one way, tail lamps the other.
        for (var d = 0; d < 2; d++) {
            let way = select(-1.0, 1.0, d == 0);
            let x = (uv.x + way * t * 16.0) / 38.0 + f32(d) * 0.43;
            let c = floor(x);
            let at = 0.2 + 0.6 * hash1(c + f32(d) * 17.0);
            let v = vec2<f32>((fract(x) - at) * 38.0, uv.y - 2.4 - f32(d) * 0.9);
            let car = exp(-dot(v, v) / (r * r)) * keep * step(0.35, hash1(c + 5.0 + f32(d) * 31.0));
            col += select(vec3<f32>(1.0, 0.07, 0.03), vec3<f32>(1.0, 0.93, 0.80), d == 0) * car * 2.0;
        }
    }

    // ---- the air between, thickest near the ground, lit by the city and by lightning
    let low = exp(-max(in.world_position.y - p.a.x, 0.0) / 260.0);
    let gone = 1.0 - exp(-dist * p.a.y * (0.45 + 0.55 * low));
    col += tint * vec3<f32>(0.55, 0.62, 0.80) * p.a.z * 0.20 * (0.4 + 0.6 * abs(n.x));
    // Warm down in the streets' glow, violet above it.
    let air = mix(vec3<f32>(0.0125, 0.0105, 0.0195), p.haze.rgb, low * low) * (0.55 + 0.45 * busy * low) + vec3<f32>(0.20, 0.23, 0.30) * p.a.z * 0.5;
    col = mix(col, air, clamp(gone, 0.0, 0.97));
    return vec4<f32>(col, 1.0);
}
