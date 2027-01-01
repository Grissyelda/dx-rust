//! The ICE Breaker's clock.

use super::*;

// ------------------------------------------------------------------------------------------------ hack tick

/// ComputerScreenHack.Tick (+ NetworkTerminal.UpdateHackDetectionTime before the hack starts).
pub(super) fn tick_hack(t: &mut Term, wx: &mut Wx, dt: f32, fill: &str) {
    let last = wx.data.get(&t.actor).map_or(-9999.0, |d| d.last_hack_time);
    let hacked = t.hacked;
    let cracking = t.crack.is_some();
    let Some(h) = t.hack.as_mut() else { return };
    let b = software::extra(h, hacked, wx.inv);
    if let Some(s) = h.soft.as_mut() {
        s.button = b;
    }
    if !h.hacking && !hacked {
        let diff = (wx.now - last) as f32;
        if diff < h.save_detection {
            h.detection = diff + 0.5;
        }
    }
    if !h.ticking {
        return;
    }
    let mut finish = false;
    let mut notify = false;
    if h.hacking {
        h.hack_t -= dt;
        h.blink -= dt;
        h.digit_t -= dt;
        if h.blink < 0.0 {
            if h.msg.is_empty() {
                h.blink = 1.0;
                h.msg = txt(wx.hud, wx.assets, "ComputerScreenHack", "HackInitializingLabel", "Initializing ICE Breaker...");
                h.msg_shown = true;
            } else {
                h.blink = 1.0 / 3.0;
                h.msg.clear();
            }
        }
        if h.digit_t < 0.0 {
            h.digit_t = 0.05;
            for i in (1..4).rev() {
                h.digits[i] = h.digits[i - 1].clone();
            }
            let chars: Vec<char> = fill.chars().collect();
            let mut s = String::new();
            for _ in 0..23 {
                let space = (h.save_hack - h.hack_t) / h.save_hack > h.rand();
                if space || chars.is_empty() {
                    s.push(' ');
                } else {
                    // Mid(digitFillerChars, Rand(Len) + 1, 1): never the first character, sometimes nothing.
                    let k = (h.rand() * chars.len() as f32) as usize + 1;
                    if let Some(c) = chars.get(k) {
                        s.push(*c);
                    }
                }
            }
            h.digits[0] = s;
        }
        if h.hack_t < 0.0 {
            h.hacking = false;
            // With the password cracker up the ICE breaker gets no further: the password has to be typed in.
            finish = !cracking;
        }
    }
    if h.detected {
        h.detection -= dt;
        h.blink -= dt;
        if h.blink < 0.0 {
            if h.msg.is_empty() {
                h.blink = 1.0;
                h.msg = txt(wx.hud, wx.assets, "ComputerScreenHack", "HackDetectedLabel", "*** WARNING ***|nINTRUDER DETECTED!");
            } else {
                h.blink = 1.0 / 3.0;
                h.msg.clear();
            }
        }
        if h.detection < 0.0 && !h.notified {
            h.notified = true;
            notify = true;
        }
    } else if !software::holds(h, dt) {
        h.detection -= dt * crate::access::hack_pace();
        if h.detection < 0.0 {
            // HackDetected.
            h.detection = 3.0; // hackDetectedDelay
            h.detected = true;
            h.blink = 1.0;
            h.msg = txt(wx.hud, wx.assets, "ComputerScreenHack", "HackDetectedLabel", "*** WARNING ***|nINTRUDER DETECTED!");
            h.msg_shown = true;
            h.red = true;
        }
    }
    if finish {
        // FinishHack.
        if let Some(h) = t.hack.as_mut() {
            h.done = true;
            h.msg = txt(wx.hud, wx.assets, "ComputerScreenHack", "HackSuccessfulLabel", "ICE Breaker Hack Successful...");
            h.msg_shown = true;
            h.digits = Default::default();
        }
        t.computer_hacked(wx);
    }
    if notify {
        t.hack_detected(wx, false);
    }
}
