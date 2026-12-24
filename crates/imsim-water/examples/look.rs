//! look <out dir>: how long the maps take, their ranges, and a few of them as pictures (raw RGBA).
use imsim_water::*;
fn main() {
    let out = std::env::args().nth(1).unwrap_or(".".into());
    let t = std::time::Instant::now();
    let w = make(&Sea::default());
    println!("{} ms, height {:.2} m, slopes {:?}, squares {:?}", t.elapsed().as_millis(), w.height, w.slope_range, w.square_range);
    for (c, s) in w.slopes.iter().enumerate() {
        let ms: f32 = s.chunks_exact(4).map(|p| p[2] as f32 / 255.0 * w.square_range[c]).sum::<f32>() / (s.len() / 4) as f32;
        println!("cascade {c}: rms slope {:.3}", ms.sqrt());
        std::fs::write(format!("{out}/slope{c}.rgba"), &s[..N * N * 4]).unwrap();
    }
    std::fs::write(format!("{out}/foam.rgba"), foam_picture(256)).unwrap();
}
