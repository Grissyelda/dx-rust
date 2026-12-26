//! Floodlit Statue (dxview's setting StatueLight): the lamps on the statue's pedestal, in the level's own light.
//!
//! Eight floodlights stand on the terrace round the pedestal's foot and shine up its walls. They light walls only: a
//! floor lies edge-on to them, so nobody walking there is lit any more than before (nor do the guards see better).

use crate::collision::BspCollision;
use crate::emissive::Emitter;
use glam::DVec3;
use std::sync::RwLock;

static SWITCH: RwLock<Option<fn() -> bool>> = RwLock::new(None);

/// dxview hands over its setting (read at every map build).
pub fn set_switch(f: fn() -> bool) {
    if let Ok(mut g) = SWITCH.write() {
        *g = Some(f);
    }
}

/// (DXL_FLOODS=1 turns them on for the examples.)
pub fn on() -> bool {
    SWITCH.read().ok().and_then(|g| *g).is_some_and(|f| f()) || std::env::var_os("DXL_FLOODS").is_some_and(|v| v == "1")
}

/// The middle of the pedestal, the same in all of the Island's maps.
const MIDDLE: DVec3 = DVec3::new(3048.0, 88.0, 0.0);
/// How far out the lamps stand, how far apart on a side, and where the terrace is.
const OUT: f64 = 880.0;
const APART: f64 = 300.0;
const TERRACE: f64 = 1040.0;

/// The pedestal's lamps, if this map has it.
pub fn lamps(map: &str, col: &BspCollision) -> Vec<Emitter> {
    if !map.to_ascii_lowercase().contains("nyc_unatcoisland") {
        return Vec::new();
    }
    let mut out = Vec::new();
    for k in 0..4 {
        let (s, c) = (k as f64 * std::f64::consts::FRAC_PI_2).sin_cos();
        // One on each side of the top deck, up the block she stands on.
        let at = MIDDLE + DVec3::new(c, s, 0.0) * 500.0 + DVec3::Z * 2540.0;
        out.push(Emitter {
            pos: at.as_vec3().to_array(),
            normal: (MIDDLE + DVec3::Z * 2700.0 - at).normalize().as_vec3().to_array(),
            two_sided: false,
            color: [0.24, 0.215, 0.165],
            radius: 620.0,
            beam: true,
        });
        let side = DVec3::new(c, s, 0.0);
        let across = DVec3::new(-s, c, 0.0);
        for w in [-APART, APART] {
            let over = MIDDLE + side * OUT + across * w + DVec3::Z * (TERRACE + 300.0);
            let hit = col.trace(over, over - DVec3::Z * 800.0, DVec3::ZERO);
            let floor = over.z - 800.0 * hit.fraction;
            if (floor - TERRACE).abs() > 60.0 {
                continue;
            }
            let at = DVec3::new(over.x, over.y, floor + 12.0);
            let aim = (MIDDLE + across * w * 0.7 + DVec3::Z * 1900.0 - at).normalize();
            out.push(Emitter {
                pos: at.as_vec3().to_array(),
                normal: aim.as_vec3().to_array(),
                two_sided: false,
                color: [0.31, 0.27, 0.20],
                radius: 1750.0,
                beam: true,
            });
        }
    }
    out
}
