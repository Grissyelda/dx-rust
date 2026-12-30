//! hitch.log: what a player's own machine can say about stutter. For every frame well over the running average: how
//! long it was, where the time went (the timed systems, the main schedule's phases, the waits for the GPU and the render
//! thread), how many pipelines were built in it, and the frames around it (one long frame, or a slow spell?). And for
//! each stretch of play, how the frame times were spread: an average hides exactly the frames one feels.
//! prof.rs holds the clocks; this only keeps and writes.

use std::collections::VecDeque;
use std::time::Instant;

/// Frames shown before and after a stutter.
const AROUND: usize = 5;
/// The spread of a stretch of play is written this often (seconds), and when the map changes.
const STRETCH: f64 = 180.0;
/// Bins of the spread: a tenth of a millisecond each; the last holds everything longer.
const BINS: usize = 2001;

#[derive(Default)]
pub struct Stutters {
    last: Option<Instant>,
    started: Option<Instant>,
    /// Running average frame time (ms).
    avg: f64,
    wrote: Option<Instant>,
    recent: VecDeque<f64>,
    /// A line waiting for the frames after it.
    waiting: Option<(String, Vec<f64>)>,
    pipelines: usize,
    map: u64,
    spread: Spread,
}

/// A histogram of frame times.
struct Spread {
    bins: Vec<u32>,
    n: u32,
    sum: f64,
    /// Sum of squares, for the deviation.
    sq: f64,
    max: f64,
}

impl Default for Spread {
    fn default() -> Self {
        Spread { bins: vec![0; BINS], n: 0, sum: 0.0, sq: 0.0, max: 0.0 }
    }
}

impl Spread {
    fn add(&mut self, ms: f64) {
        self.bins[((ms * 10.0) as usize).min(BINS - 1)] += 1;
        self.n += 1;
        self.sum += ms;
        self.sq += ms * ms;
        self.max = self.max.max(ms);
    }

    /// The frame time that `q` (0..1) of the frames don't exceed.
    fn at(&self, q: f64) -> f64 {
        let want = ((self.n as f64 * q).ceil() as u32).max(1);
        let mut seen = 0;
        for (i, c) in self.bins.iter().enumerate() {
            seen += c;
            if seen >= want {
                return if i == BINS - 1 { self.max } else { (i as f64 + 1.0) / 10.0 };
            }
        }
        self.max
    }

    fn over(&self, ms: f64) -> u32 {
        self.bins[((ms * 10.0) as usize).min(BINS - 1)..].iter().sum()
    }

    fn line(&self) -> String {
        let n = self.n.max(1) as f64;
        let mean = self.sum / n;
        format!(
            "play {:.0} s: {} frames, mean {mean:.1} ms (deviation {:.1}), p50 {:.1}, p95 {:.1}, p99 {:.1}, p99.9 {:.1}, longest {:.1}; over 16.7 ms {}, over 25 {}, over 33.3 {}, over 50 {}",
            self.sum / 1000.0,
            self.n,
            (self.sq / n - mean * mean).max(0.0).sqrt(),
            self.at(0.5),
            self.at(0.95),
            self.at(0.99),
            self.at(0.999),
            self.max,
            self.over(16.7),
            self.over(25.0),
            self.over(33.3),
            self.over(50.0),
        )
    }
}

fn list(v: impl IntoIterator<Item = f64>) -> String {
    v.into_iter().map(|x| format!("{x:.0}")).collect::<Vec<_>>().join(" ")
}

impl Stutters {
    /// A frame ended: `parts` is what was timed in it.
    pub fn frame(&mut self, now: Instant, mut parts: Vec<(&'static str, f64)>) {
        let first = self.started.is_none();
        let start = *self.started.get_or_insert(now);
        if first {
            if let Some(p) = super::prof::process_start() {
                super::prof::hitch_line(&format!("--- start-up to the first frame: {:.0} ms", (now - p).as_secs_f64() * 1000.0));
            }
        }
        let made = crate::remaster::pipeline_stats().0;
        let new_pipelines = made.saturating_sub(std::mem::replace(&mut self.pipelines, made));
        let map = crate::loader::generation();
        if std::mem::replace(&mut self.map, map) != map {
            self.end_stretch();
        }
        let Some(last) = self.last.replace(now) else { return };
        let ms = (now - last).as_secs_f64() * 1000.0;
        let at = (now - start).as_secs_f64();

        // The frames after a stutter complete its line.
        if let Some((_, after)) = self.waiting.as_mut() {
            after.push(ms);
        }
        if self.waiting.as_ref().is_some_and(|(_, a)| a.len() >= AROUND) {
            self.write_waiting();
        }

        // Frames well over the running average (2.5 times, and at least 40 ms), one line per half second at most.
        let settled = at > 10.0;
        let stutter = settled
            && self.avg > 0.0
            && ms > (self.avg * 2.5).max(40.0)
            && (ms > 400.0 || self.wrote.is_none_or(|t| (now - t).as_secs_f64() > 0.5));
        // (A long frame moves the average a little; a machine that is slow all the time still gets there.)
        self.avg = if self.avg == 0.0 { ms } else { self.avg * 0.95 + ms.min(self.avg * 3.0 + 20.0) * 0.05 };
        if stutter {
            self.wrote = Some(now);
            self.write_waiting();
            parts.sort_by(|a, b| b.1.total_cmp(&a.1));
            let mut text = format!("stutter {ms:.0} ms (avg {:.1}) at {at:.1} s:", self.avg);
            for (k, v) in parts.iter().take(8) {
                text.push_str(&format!(" {k} {v:.1}"));
            }
            if new_pipelines > 0 {
                text.push_str(&format!("; {new_pipelines} pipelines built"));
            }
            text.push_str(&format!("; before it {}", list(self.recent.iter().copied())));
            self.waiting = Some((text, Vec::new()));
        }
        if self.recent.len() == AROUND {
            self.recent.pop_front();
        }
        self.recent.push_back(ms);

        // Play only: not loads, menus, or a window left behind another.
        let playing = !crate::loader::busy()
            && !crate::loader::settling()
            && !crate::remaster::covered()
            && !crate::menus::open()
            && !crate::menus::intro_map()
            && !crate::platform::backgrounded()
            && !super::framecap::in_background();
        if playing {
            self.spread.add(ms);
            if self.spread.sum >= STRETCH * 1000.0 {
                self.end_stretch();
            }
        }
    }

    fn write_waiting(&mut self) {
        if let Some((text, after)) = self.waiting.take() {
            super::prof::hitch_line(&format!("{text}, after {}", list(after)));
        }
    }

    fn end_stretch(&mut self) {
        let s = std::mem::take(&mut self.spread);
        if s.n >= 300 {
            super::prof::hitch_line(&s.line());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_spread_finds_the_long_frames() {
        let mut s = Spread::default();
        for _ in 0..990 {
            s.add(8.0);
        }
        for _ in 0..9 {
            s.add(30.0);
        }
        s.add(500.0);
        assert!((s.at(0.5) - 8.1).abs() < 0.01, "{}", s.at(0.5));
        assert!((s.at(0.999) - 30.1).abs() < 0.01, "{}", s.at(0.999));
        assert_eq!((s.at(1.0), s.over(25.0), s.over(50.0)), (500.0, 10, 1));
    }
}
