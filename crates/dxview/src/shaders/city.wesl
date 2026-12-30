// The city beyond the map (city.rs): towers a mile or two out across the water, at night. Each wall knows its own metres
// (uv: along, height over the street) and its building (uv_b: seed, kind; colour: the stone's tint, alpha = height / 1000), and
// the lights are worked out here, never finer than the picture can show: where windows are smaller than a couple of pixels
// they gather into bigger patches of light, the same ones wherever the player stands, so nothing sparkles or crawls.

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
    // x: which city (0 New York, 1 Hong Kong, 2 Paris), yz: the middle of the map (world x, z).
    b: vec4<f32>,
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

// The light of one patch of windows (`s` across and floors high).
fn patch_light(cell: vec2<f32>, s: f32, seed: f32, lit: f32, cool: f32, many: f32) -> vec3<f32> {
    let h = hash3(vec3<f32>(cell, seed * 917.0 + s));
    // Whole floors at work, and floors gone dark.
    let floor_h = hash3(vec3<f32>(floor((cell.y + 0.5) * min(s, 2.0) * 0.5), seed * 311.0, 5.0));
    let share = clamp(lit * (0.45 + 1.3 * floor_h * floor_h), 0.0, 0.92);
    // One window is on or off; a patch of many is something in between.
    let on = mix(select(0.0, 1.0, h < share), clamp(share * (0.35 + 1.5 * hash1(h * 31.0)), 0.0, 1.0), many);
    let strength = 0.35 + 1.1 * hash1(h * 57.0 + 0.3);
    return room(hash1(h * 23.0 + seed), cool) * on * mix(strength, 0.75, many);
}

// The windows of a wall in patches of one size, each pixel the true mean of what it covers: a light on the edge of a pixel
// passes into the next one evenly as the player walks, and never blinks.
fn windows(uv: vec2<f32>, foot: vec2<f32>, bay: vec2<f32>, s: f32, soft: f32, seed: f32, lit: f32, cool: f32) -> vec3<f32> {
    let q = uv / (bay * s);
    let w = max(foot * 1.3 / (bay * s), vec2<f32>(0.02));
    let lo = q - w * 0.5;
    let hi = q + w * 0.5;
    let first = floor(lo);
    // (Single windows a pixel or three wide are drawn like the small patches beside them.)
    let many = max(1.0 - 1.0 / sqrt(s), 0.3 * soft);
    let pane = vec2<f32>(0.31, 0.27) * mix(vec2<f32>(1.0), vec2<f32>(1.45, 1.6), many);
    var sum = vec3<f32>(0.0);
    for (var i = 0; i < 4; i++) {
        let cell = first + vec2<f32>(f32(i & 1), f32(i >> 1));
        let over = max(min(hi, cell + 0.5 + pane) - max(lo, cell + 0.5 - pane), vec2<f32>(0.0)) / w;
        let share = over.x * over.y;
        if (share > 0.0) {
            sum += patch_light(cell, s, seed, lit, cool, many) * share;
        }
    }
    // Seen along the wall, more than those four crowd into a pixel: their mean.
    let mean = mix(vec3<f32>(1.0, 0.62, 0.30), vec3<f32>(0.85, 0.89, 0.89), cool) * lit * 0.88 * mix(0.9, 0.82, many) * 4.0 * pane.x * pane.y;
    return mix(sum, mean, smoothstep(0.9, 1.7, max(w.x, w.y)));
}

// A made-up letter: a few strokes across and down in a square, no two alike.
fn letter(q: vec2<f32>, h: f32) -> f32 {
    let f = fract(q);
    var ink = 0.0;
    for (var i = 0; i < 3; i++) {
        let k = f32(i);
        let y = 0.18 + 0.32 * k + 0.10 * (hash1(h * 71.0 + k) - 0.5);
        let x0 = 0.14 + 0.25 * step(0.6, hash1(h * 37.0 + k));
        let x1 = 0.86 - 0.25 * step(0.65, hash1(h * 53.0 + k));
        ink = max(ink, step(abs(f.y - y), 0.055) * step(x0, f.x) * step(f.x, x1) * step(0.15, hash1(h * 19.0 + k)));
        let x = 0.24 + 0.26 * k + 0.08 * (hash1(h * 91.0 + k) - 0.5);
        let y0 = 0.12 + 0.35 * step(0.6, hash1(h * 43.0 + k));
        let y1 = 0.88 - 0.35 * step(0.6, hash1(h * 61.0 + k));
        ink = max(ink, step(abs(f.x - x), 0.05) * step(y0, f.y) * step(f.y, y1) * step(0.3, hash1(h * 29.0 + k)));
    }
    return ink;
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let uv = in.uv;
    let foot = max(vec2<f32>(fwidth(uv.x), fwidth(uv.y)), vec2<f32>(1e-3));
    // (Carried across a wall, a number comes out a hair different at every pixel, and the hashes below make another building
    // of each hair: back onto the steps the mesh was built with.)
    let seed = floor(in.uv_b.x * 8192.0 + 0.5) / 8192.0;
    let kind = i32(in.uv_b.y + 0.5);
    let tint = in.color.rgb;
    let tall = in.color.a * 1000.0;
    if (kind == 7) {
        // The city's light caught in the smoke over it: amber at the roofs, gone some way up; drifting banks of it.
        let up = clamp(uv.y, 0.0, 1.0);
        // (Whole turns of the horizon, so it meets itself.)
        let bank = 0.72 + 0.20 * sin(uv.x * 9.0 + globals.time * 0.011) + 0.13 * sin(uv.x * 23.0 - globals.time * 0.017 + up * 3.0);
        let fall = pow(1.0 - up, 3.0) * smoothstep(0.0, 0.04, up);
        var c = mix(vec3<f32>(0.030, 0.021, 0.019), vec3<f32>(0.078, 0.038, 0.014), pow(1.0 - up, 5.0));
        if (p.b.x > 0.5 && p.b.x < 1.5) {
            // (Hong Kong's is half neon.)
            c = mix(vec3<f32>(0.020, 0.018, 0.034), vec3<f32>(0.066, 0.034, 0.034), pow(1.0 - up, 4.0));
        }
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
    let paris = p.b.x > 1.5;
    let hk = p.b.x > 0.5 && !paris;
    let street = exp(-max(uv.y, 0.0) / select(mix(9.0, 24.0, h2), 7.0, paris));
    col += tint * select(vec3<f32>(0.62, 0.27, 0.075), vec3<f32>(0.46, 0.22, 0.13), hk) * street * busy * select(select(0.55, 0.24, hk), 0.15, paris);

    if (kind == 0 || kind == 2) {
        // ---- windows
        var bay = vec2<f32>(mix(2.8, 4.6, h1), mix(3.4, 4.3, h2));
        if (hk) { bay = vec2<f32>(mix(2.4, 3.4, h1), 2.9); }
        if (paris) { bay = vec2<f32>(mix(2.3, 2.9, h1), 3.4); }
        // How finely a building is drawn goes by how far it stands from the middle of the map, not from the player:
        // its lights stay the same lights wherever he walks (a zoom shows more).
        let pixel = 2.0 / (view.clip_from_view[1][1] * view.viewport.w) * length(in.world_position.xz - p.b.yz);
        let need = max(max(pixel * 1.6 / bay.x, pixel * 1.6 / bay.y), 1.0);
        let s = exp2(floor(log2(need) + 0.45 + 0.4 * hash1(seed + 0.23)));
        // One in five stands nearly dark; a few work the whole night. Fewer lights the higher up.
        var lit = select(0.07 + 0.36 * h3 * h3, 0.025, hash1(seed + 0.93) < 0.2) * p.a.w;
        if (hk) { lit = lit * 1.35 + 0.07; }
        if (paris) { lit = 0.05 + 0.16 * h3; }
        lit *= mix(1.25, 0.75, clamp(uv.y / max(tall, 1.0), 0.0, 1.0));
        // Offices are cooler and whiter, homes warm.
        var cool = select(0.10, 0.50, h1 > 0.70);
        if (hk) { cool = 0.28 + 0.45 * h2; }
        if (paris) { cool = 0.04; }
        let e = windows(uv, foot, bay, s, smoothstep(0.12, 0.3, pixel / min(bay.x, bay.y)), seed, lit, cool);
        // (Close by, a window is a lit room behind glass, not a lamp.)
        col += e * mix(1.0, select(2.2, 1.3, hk || paris), hash1(seed + 0.52)) * select(1.0, mix(0.5, 1.0, smoothstep(150.0, 600.0, dist)), hk || paris) * mix(vec3<f32>(1.0), tint * 1.6, 0.35);
        // Ribs up the taller fronts catch a little of it.
        col *= 0.88 + 0.12 * stripe(uv.x / (bay.x * 4.0), foot.x / (bay.x * 4.0), 0.12, 0.88);
    }
    if (kind == 0 && tall > 110.0 && h2 > select(0.93, 0.80, hk)) {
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
    if (kind == 9) {
        // ---- neon: letters glowing on a dark board; far off, its colour alone
        let cell = floor(uv);
        let ink = letter(uv, hash3(vec3<f32>(cell, seed * 311.0)));
        let far = smoothstep(0.05, 0.22, max(foot.x, foot.y));
        // One in eight has a bad tube; one in six runs its letters in turn.
        var on = 1.0;
        if (h1 > 0.88) { on = 0.35 + 0.65 * step(0.25, hash1(floor(t * 9.0) + seed * 77.0) + step(0.5, sin(t * 0.7 + seed * 30.0))); }
        else if (h1 > 0.72) { on = 0.35 + 0.65 * smoothstep(-0.2, 0.5, sin(t * 1.8 - (uv.x + uv.y) * 0.9 + seed * 20.0)); }
        let hot = mix(tint, vec3<f32>(1.0), 0.16);
        col = tint * tint * 0.035 + hot * mix(ink * 1.9, 0.42, far) * on * mix(0.6, 1.2, h3);
    }
    if (kind == 10) {
        // Lines of light up a tower's edges, a slow wave running up them.
        let wave = 0.55 + 0.45 * sin(uv.y * 0.035 - t * 0.55 + seed * 25.0);
        col = tint * (0.35 + 0.95 * wave * wave);
    }
    if (kind == 11) {
        // ---- the hills: dark woods, a road's lamps winding up them and a few houses
        let tree = vnoise1(uv.x / 9.0) * 0.5 + vnoise1(uv.x / 23.0 + uv.y / 15.0) * 0.5;
        col = vec3<f32>(0.0050, 0.0068, 0.0070) * (0.6 + 0.7 * tree) * (1.0 + 0.8 * moon);
        let r = max(max(foot.x, foot.y) * 0.8, 1.6);
        let keep = (1.6 / r) * (1.6 / r);
        for (var k = 0; k < 2; k++) {
            let size = select(vec2<f32>(46.0, 30.0), vec2<f32>(30.0, 400.0), k == 1);
            var q = uv;
            if (k == 1) { q.y -= 70.0 + 38.0 * sin(uv.x / 210.0) + 200.0; }
            let id = floor(q / size);
            let h = hash3(vec3<f32>(id, 3.0 + f32(k)));
            let at = select(vec2<f32>(0.2 + 0.6 * h, 0.2 + 0.6 * hash1(h * 91.0)), vec2<f32>(0.5, 0.5), k == 1);
            let d = (fract(q / size) - at) * size;
            let few = select(step(0.80 + 0.17 * clamp(uv.y / 220.0, 0.0, 1.0), h), step(0.3, h), k == 1);
            col += mix(vec3<f32>(1.0, 0.62, 0.28), vec3<f32>(0.9, 0.95, 1.0), step(0.93, h)) * exp(-dot(d, d) / (r * r)) * keep * few * 1.6;
        }
    }
    if (kind == 12) {
        // ---- zinc: seams down the slope, dormers in a row, a few lit
        let bay = 3.4;
        let d = stripe(uv.x / bay, foot.x / bay, 0.30, 0.70) * smoothstep(0.7, 1.0, uv.y) * smoothstep(3.6, 3.3, uv.y);
        let h = hash3(vec3<f32>(floor(uv.x / bay), seed * 517.0, 2.0));
        let zinc = tint * (vec3<f32>(0.012, 0.014, 0.019) + vec3<f32>(0.030, 0.036, 0.050) * moon);
        col = zinc * (0.86 + 0.14 * stripe(uv.x / 0.85, foot.x / 0.85, 0.1, 0.9)) + tint * vec3<f32>(0.10, 0.05, 0.02) * exp(-uv.y / 2.0) * busy * 0.4;
        col = mix(col, room(hash1(h * 23.0), 0.04) * step(h, 0.17) * 0.8 + vec3<f32>(0.008), d * 0.85);
    }
    if (kind == 13) {
        // ---- the iron tower: crossed girders in gold light, brightest over each platform
        let cell = clamp(tall * 0.05 * (1.15 - uv.y / tall), 3.2, 15.0);
        let q = vec2<f32>(uv.x, uv.y) / cell;
        let w = max(max(foot.x, foot.y) / cell, 0.01);
        let a = abs(fract(q.x + q.y) - 0.5);
        let b = abs(fract(q.x - q.y) - 0.5);
        let bar = max(max(smoothstep(0.10 + w, 0.10, 0.5 - a), smoothstep(0.10 + w, 0.10, 0.5 - b)), smoothstep(0.10 + w, 0.10, abs(fract(q.y) - 0.5)));
        let near = 1.0 - smoothstep(0.25, 0.6, w);
        if (near > 0.5 && bar < 0.25) {
            discard;
        }
        let deck = select(select(select(0.0, 57.0, uv.y > 57.0), 115.0, uv.y > 115.0), 276.0, uv.y > 276.0);
        let pool = exp(-(uv.y - deck) / 42.0);
        col = tint * (0.16 + 0.42 * pool) * mix(0.62, 0.55 + 0.45 * bar, near);
    }
    if (kind == 14) {
        // ---- stone in floodlight, strongest at its foot; columns and ledges in relief
        let up = clamp(uv.y / max(tall, 1.0), 0.0, 1.0);
        let ribs = 0.62 + 0.38 * stripe(uv.x / 3.6, foot.x / 3.6, 0.22, 0.86);
        let ledge = 0.80 + 0.20 * stripe(uv.y / 11.0, foot.y / 11.0, 0.10, 0.96);
        let facing = 0.45 + 0.55 * abs(dot(n, normalize(vec3<f32>(away.x, 0.0, away.z))));
        col += tint * vec3<f32>(1.0, 0.74, 0.42) * mix(0.34, 0.10, sqrt(up)) * ribs * ledge * facing;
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
