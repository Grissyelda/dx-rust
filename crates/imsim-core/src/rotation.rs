//! Random turns that favour a given direction.

/// A random offset (radians, within half a turn either way) that favours small turns: `focus` 0 spreads picks evenly,
/// 1 keeps most of them close to zero. `r` is a uniform random number in 0..1.
/// native: Actor.RandomBiasedRotation
pub fn biased_offset(focus: f64, r: f64) -> f64 {
    // The focus becomes a split point k in 0.5..1. A pick's size below k is squeezed into 0..(1-k); above it, spread
    // over (1-k)..1, so the larger k is, the more picks stay near the middle.
    let k = (focus.clamp(0.0, 1.0) + 1.0) * 0.5;
    let s = r * 2.0 - 1.0;
    let a = s.abs();
    let shaped = if a <= k { a * (1.0 - k) / k } else { (a - k) * k / (1.0 - k) + (1.0 - k) };
    // (Unreal's scale: -32768 below the middle, 32767 above, of a 65536-unit turn.)
    let units = if s < 0.0 { -32768.0 } else { 32767.0 };
    shaped * units / 65536.0 * std::f64::consts::TAU
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::PI;

    #[test]
    fn stays_within_half_a_turn_and_favours_the_middle() {
        let picks: Vec<f64> = (0..1000).map(|i| biased_offset(1.0, (i as f64 + 0.5) / 1000.0)).collect();
        assert!(picks.iter().all(|p| p.abs() <= PI + 1e-9));
        let near = picks.iter().filter(|p| p.abs() < 0.1).count();
        let even: Vec<f64> = (0..1000).map(|i| biased_offset(0.0, (i as f64 + 0.5) / 1000.0)).collect();
        let near_even = even.iter().filter(|p| p.abs() < 0.1).count();
        assert!(near > near_even);
    }
}
