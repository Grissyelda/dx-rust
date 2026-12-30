//! Rotations as the original turns them (65536 to a full turn).

const UNIT: f64 = std::f64::consts::PI / 32768.0;

/// The way a rotation faces.
pub fn rot_to_vec(r: [i32; 3]) -> [f32; 3] {
    let (p, y) = (r[0] as f64 * UNIT, r[1] as f64 * UNIT);
    [(p.cos() * y.cos()) as f32, (p.cos() * y.sin()) as f32, p.sin() as f32]
}

pub fn vec_to_rot(v: [f32; 3]) -> [i32; 3] {
    let (x, y, z) = (v[0] as f64, v[1] as f64, v[2] as f64);
    [(z.atan2((x * x + y * y).sqrt()) / UNIT) as i32, (y.atan2(x) / UNIT) as i32, 0]
}

/// The three axes of a rotation: forward, right, up.
pub fn axes(r: [i32; 3]) -> [[f32; 3]; 3] {
    let a = r.map(|x| x as f64 * UNIT);
    let ((sp, cp), (sy, cy), (sr, cr)) = (a[0].sin_cos(), a[1].sin_cos(), a[2].sin_cos());
    [
        [cp * cy, cp * sy, sp],
        [sr * sp * cy - cr * sy, sr * sp * sy + cr * cy, -sr * cp],
        [-(cr * sp * cy + sr * sy), cy * sr - cr * sp * sy, cr * cp],
    ]
    .map(|v| v.map(|x| x as f32))
}

pub fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

pub fn size(a: [f32; 3]) -> f32 {
    dot(a, a).sqrt()
}
