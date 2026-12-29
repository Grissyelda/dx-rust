//! A small always-available profiler: `DXVIEW_PROF=1` times the main systems and frames and prints a table every
//! five seconds (average and worst ms per system, frame time average / 99th percentile / worst, frames over
//! 25 ms), so performance can be measured on the user's machine from the log.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Instant;

static ON: AtomicBool = AtomicBool::new(false);
/// Per scope: total ms, calls, worst ms, allocations (alloc.rs counts them while profiling).
static STATS: Mutex<Option<HashMap<&'static str, (f64, u32, f64, u64)>>> = Mutex::new(None);
/// Always on (DXVIEW_NO_HITCHLOG turns it off): this frame's scope times, so a frame that takes over 400 ms is
/// written to hitch.log beside the exe with what it spent its time on.
static HITCH: AtomicBool = AtomicBool::new(true);
static FRAME: Mutex<Vec<(&'static str, f64)>> = Mutex::new(Vec::new());

static PROCESS_START: Mutex<Option<Instant>> = Mutex::new(None);

pub fn init() {
    if let Ok(mut p) = PROCESS_START.lock() {
        *p = Some(Instant::now());
    }
    ON.store(env_on!("DXVIEW_PROF"), Ordering::Relaxed);
    if ON.load(Ordering::Relaxed) {
        crate::alloc::enable();
        if env_on!("DXVIEW_HEAPPROF") {
            crate::alloc::enable_heap_profile();
        }
    }
    HITCH.store(!env_on!("DXVIEW_NO_HITCHLOG"), Ordering::Relaxed);
}

/// Note a slow piece of work outside the per-frame scopes (a level load, a view model build) in hitch.log.
/// Load breakdown: time since the previous mark, per step of building a map (setup and the first frames' heavy
/// systems), reported once to stdout and hitch.log by load_report().
static LOAD: std::sync::Mutex<Option<(std::time::Instant, String, f64)>> = std::sync::Mutex::new(None);

pub fn load_mark(label: &str) {
    // With DXVIEW_PROF also the heap each step added ("+N MB").
    let heap = if on() { crate::alloc::process().map_or(0.0, |p| p.commit as f64 / 1048576.0) } else { 0.0 };
    if let Ok(mut g) = LOAD.lock() {
        let now = std::time::Instant::now();
        match g.as_mut() {
            Some((t, s, h)) if label != "start" => {
                s.push_str(&format!(" {label} {:.0}", now.duration_since(*t).as_secs_f64() * 1000.0));
                if on() {
                    s.push_str(&format!(" (+{:.0} MB)", heap - *h));
                }
                *t = now;
                *h = heap;
            }
            _ => *g = Some((now, String::new(), heap)),
        }
    }
}

/// With DXVIEW_PROF: the heap's committed size at a point of start-up / loading ("PROF heap <what>: N MB").
pub fn mem_mark(what: &str) {
    if !on() {
        return;
    }
    if let Some(p) = crate::alloc::process() {
        println!(
            "PROF heap {what}: {:.0} MB live, {:.0} MB committed, {:.0} MB resident",
            crate::alloc::live_bytes() as f64 / 1048576.0,
            p.commit as f64 / 1048576.0,
            p.rss as f64 / 1048576.0
        );
    }
    crate::alloc::heap_report(what);
}

/// With DXVIEW_PROF: what a built level holds in RAM (the larger parts), once per map as "PROF level-mem".
pub fn level_memory(l: &dx_level::Level) {
    if !on() {
        return;
    }
    fn v<T>(x: &Vec<T>) -> usize {
        x.capacity() * std::mem::size_of::<T>()
    }
    const MB: f64 = 1024.0 * 1024.0;
    let tex: usize = l.textures.iter().map(|t| t.mips.iter().map(|m| m.capacity()).sum::<usize>()).sum();
    let batches: usize = l
        .batches
        .iter()
        .map(|b| v(&b.positions) + v(&b.normals) + v(&b.uvs) + v(&b.uvs1) + v(&b.colors) + v(&b.light_ids) + v(&b.indices))
        .sum();
    let parts: usize = l
        .mesh_actors
        .iter()
        .flat_map(|m| m.parts.iter())
        .map(|p| v(&p.positions) + v(&p.normals) + v(&p.uvs) + v(&p.indices) + v(&p.vert_ids) + v(&p.slots))
        .sum();
    let mut seen = std::collections::HashSet::new();
    let mut anim = 0usize;
    let mut anim_n = 0usize;
    for m in &l.mesh_actors {
        if let Some(a) = &m.anim {
            if seen.insert(std::sync::Arc::as_ptr(&a.mesh) as usize) {
                anim += v(&a.mesh.verts) + v(&a.mesh.weapon_tri);
                anim_n += 1;
            }
        }
    }
    let lm = l.lightmap.as_ref().map_or(0, |a| v(&a.rgba) + v(&a.mask));
    println!(
        "PROF level-mem {}: textures {:.1} MB, surface batches {:.1} MB, mesh parts {:.1} MB, vertex animation {:.1} MB ({anim_n} meshes), lightmap {:.1} MB, {} actors",
        l.name,
        tex as f64 / MB,
        batches as f64 / MB,
        parts as f64 / MB,
        anim as f64 / MB,
        lm as f64 / MB,
        l.actors.len()
    );
}

pub fn load_report() {
    if let Ok(mut g) = LOAD.lock() {
        if let Some((_, s, _)) = g.take() {
            println!("PROF load:{s}");
            hitch_write(&format!("load breakdown (ms):{s}\n"));
        }
    }
}

pub fn hitch_note(what: &str, ms: f64) {
    if ms > 250.0 && HITCH.load(Ordering::Relaxed) {
        hitch_write(&format!("{what}: {ms:.0} ms\n"));
    }
}

/// A line of its own in hitch.log (when it's on).
pub fn hitch_line(text: &str) {
    if HITCH.load(Ordering::Relaxed) {
        hitch_write(&format!("{text}\n"));
    }
}

/// Frame times while a cut scene or a conversation's camera runs, written to hitch.log when it ends: whether the
/// camera moves were smooth (VSync with frames now and then over the refresh shows as judder).
pub fn scene_frames_system(time: bevy::prelude::Res<bevy::prelude::Time<bevy::prelude::Real>>, mut v: bevy::prelude::Local<Vec<f32>>) {
    let on = crate::cinematic::active() || crate::consys::third_person();
    if on {
        v.push(time.delta_secs() * 1000.0);
        return;
    }
    if v.len() < 30 {
        v.clear();
        return;
    }
    let mut s = std::mem::take(&mut *v);
    let n = s.len();
    let mean = s.iter().sum::<f32>() / n as f32;
    let over = |ms: f32| s.iter().filter(|&&x| x > ms).count();
    let (o17, o25, o40) = (over(17.5), over(25.0), over(40.0));
    s.sort_by(|a, b| a.total_cmp(b));
    hitch_line(&format!(
        "scene frames: {n}, mean {mean:.1} ms, p50 {:.1}, p95 {:.1}, max {:.1}; over 17.5 ms {o17}, over 25 {o25}, over 40 {o40}",
        s[n / 2],
        s[(n * 95 / 100).min(n - 1)],
        s[n - 1]
    ));
}

fn hitch_write(text: &str) {
    use std::io::Write;
    // At most 300 lines a run (a slow GPU would otherwise log every frame).
    static LINES: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    if LINES.fetch_add(1, Ordering::Relaxed) >= 300 {
        return;
    }
    let path = unreal_pkg::paths::data_dir().join("hitch.log");
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = f.write_all(text.as_bytes());
    }
}

pub struct Scope(&'static str, Instant, u64);

impl Drop for Scope {
    fn drop(&mut self) {
        crate::watchdog::leave(self.0);
        let ms = self.1.elapsed().as_secs_f64() * 1000.0;
        if HITCH.load(Ordering::Relaxed) && ms > 1.0 {
            if let Ok(mut f) = FRAME.lock() {
                f.push((self.0, ms));
            }
        }
        if !ON.load(Ordering::Relaxed) {
            return;
        }
        let allocs = crate::alloc::thread_count().saturating_sub(self.2);
        if let Ok(mut g) = STATS.lock() {
            let e = g.get_or_insert_with(HashMap::new).entry(self.0).or_insert((0.0, 0, 0.0, 0));
            e.0 += ms;
            e.1 += 1;
            e.2 = e.2.max(ms);
            e.3 += allocs;
        }
        if let Ok(mut p) = PACE.lock() {
            p.push((self.0, ms));
        }
    }
}

/// With DXVIEW_PROF: this frame's scopes, whatever their length.
static PACE: Mutex<Vec<(&'static str, f64)>> = Mutex::new(Vec::new());

/// The frame's waits (vendor/bevy_render frame_times.rs), as if they were scopes: the graphics card behind (no
/// picture to draw into yet), handing pictures over, the render thread's own work, the main thread waiting for it.
fn frame_clocks() -> [(&'static str, f64); 4] {
    use bevy::render::renderer::frame_times::{ACQUIRE, MAIN_WAIT, PRESENT, RENDER};
    let (a, p, r) = (ACQUIRE.take(), PRESENT.take(), RENDER.take());
    [("[wait for GPU]", a), ("[present]", p), ("[render thread work]", (r - a - p).max(0.0)), ("[wait for render thread]", MAIN_WAIT.take())]
}

/// How even the frames are, and what sets the slowest tenth apart from the usual ones: per scope, its mean in those
/// frames less its median over all.
fn pace_report(frames: &mut Vec<(f64, Vec<(&'static str, f64)>)>) -> String {
    let n = frames.len();
    if n < 40 {
        frames.clear();
        return String::new();
    }
    let swing = frames.windows(2).map(|w| (w[1].0 - w[0].0).abs()).sum::<f64>() / (n - 1) as f64;
    let mut t: Vec<f64> = frames.iter().map(|f| f.0).collect();
    t.sort_by(f64::total_cmp);
    let at = |q: usize| t[(n * q / 100).min(n - 1)];
    let mut out = format!(
        "PROF pace: p5 {:.2}, p50 {:.2}, p90 {:.2}, p95 {:.2}, p99 {:.2} ms; from one frame to the next {swing:.2} ms\n",
        at(5), at(50), at(90), at(95), at(99)
    );
    let slow = at(90);
    let mut per: HashMap<&'static str, (Vec<f64>, f64)> = HashMap::new();
    let mut slow_n = 0;
    for (ms, scopes) in frames.iter() {
        let is_slow = *ms >= slow;
        slow_n += is_slow as usize;
        let mut sum: HashMap<&'static str, f64> = HashMap::new();
        for (k, v) in scopes {
            *sum.entry(k).or_default() += v;
        }
        for (k, v) in sum {
            let e = per.entry(k).or_default();
            e.0.push(v);
            if is_slow {
                e.1 += v;
            }
        }
    }
    let mut v: Vec<(&'static str, f64, f64)> = per
        .into_iter()
        .map(|(k, (mut all, slow_sum))| {
            // (A scope that didn't run in a frame took no time in it.)
            all.resize(n, 0.0);
            all.sort_by(f64::total_cmp);
            (k, all[n / 2], slow_sum / slow_n.max(1) as f64)
        })
        .collect();
    v.sort_by(|a, b| (b.2 - b.1).total_cmp(&(a.2 - a.1)));
    for (k, median, slow) in v.iter().take(14).filter(|x| x.2 - x.1 > 0.05) {
        out.push_str(&format!("PROF   slow frames: {k:<36} {median:6.2} -> {slow:6.2} ms\n"));
    }
    frames.clear();
    out
}

/// Time the rest of the enclosing scope under `name` (no cost when profiling is off).
#[inline]
pub fn on() -> bool {
    ON.load(Ordering::Relaxed)
}

pub fn scope(name: &'static str) -> Option<Scope> {
    (ON.load(Ordering::Relaxed) || HITCH.load(Ordering::Relaxed)).then(|| {
        crate::watchdog::enter(name);
        Scope(name, Instant::now(), crate::alloc::thread_count())
    })
}

#[derive(Default)]
pub struct ProfState {
    frames: Vec<f64>,
    last: Option<Instant>,
    since: f64,
    hitch_last: Option<Instant>,
    started: Option<Instant>,
    /// Running average frame time (ms) and the last stutter line written.
    avg: f64,
    stutter_at: Option<Instant>,
    /// With DXVIEW_PROF: each frame's time and scopes since the last report.
    pace: Vec<(f64, Vec<(&'static str, f64)>)>,
}

pub fn prof_report_system(
    mut st: bevy::prelude::Local<ProfState>,
    diags: Option<bevy::prelude::Res<bevy::diagnostic::DiagnosticsStore>>,
) {
    crate::watchdog::beat();
    let now = Instant::now();
    let clocks = frame_clocks();
    // The hitch log: frames over 250 ms after the first 10 s (loading has its own lines).
    if HITCH.load(Ordering::Relaxed) {
        if st.started.is_none() {
            // Start-up: process start to the first frame.
            if let Some(p) = PROCESS_START.lock().ok().and_then(|p| *p) {
                hitch_write(&format!("--- start-up to the first frame: {:.0} ms\n", (now - p).as_secs_f64() * 1000.0));
            }
        }
        let start = *st.started.get_or_insert(now);
        if let Some(l) = st.hitch_last {
            let ms = (now - l).as_secs_f64() * 1000.0;
            let mut f = FRAME.lock().map(|mut f| std::mem::take(&mut *f)).unwrap_or_default();
            f.extend(clocks.iter().filter(|c| c.1 > 2.0));
            // Stutters: frames well over the running average (2.5x and at least 40 ms) in play, one line per
            // half second at most - what made the frame long, so moving about can be traced.
            let settled = (now - start).as_secs_f64() > 10.0;
            let stutter = settled
                && ms <= 400.0
                && st.avg > 0.0
                && ms > (st.avg * 2.5).max(40.0)
                && st.stutter_at.is_none_or(|t| (now - t).as_secs_f64() > 0.5);
            st.avg = if st.avg == 0.0 { ms } else { st.avg * 0.95 + ms.min(200.0) * 0.05 };
            if stutter {
                st.stutter_at = Some(now);
                f.sort_by(|a, b| b.1.total_cmp(&a.1));
                let mut text = format!("stutter {ms:.0} ms (avg {:.1}) at {:.1} s:", st.avg, (now - start).as_secs_f64());
                for (k, v) in f.iter().take(6) {
                    text.push_str(&format!(" {k} {v:.1}"));
                }
                text.push('\n');
                hitch_write(&text);
            }
            if ms > 400.0 && settled {
                f.sort_by(|a, b| b.1.total_cmp(&a.1));
                let mut text = format!("frame {ms:.0} ms at {:.1} s:", (now - start).as_secs_f64());
                for (k, v) in f.iter().take(8) {
                    text.push_str(&format!(" {k} {v:.0}"));
                }
                text.push('\n');
                hitch_write(&text);
            }
        }
        st.hitch_last = Some(now);
    }
    if !ON.load(Ordering::Relaxed) {
        return;
    }
    if let Some(l) = st.last {
        let ms = (now - l).as_secs_f64() * 1000.0;
        st.frames.push(ms);
        st.since += ms;
        let mut scopes = PACE.lock().map(|mut p| std::mem::take(&mut *p)).unwrap_or_default();
        scopes.extend(clocks);
        st.pace.push((ms, scopes));
    }
    st.last = Some(now);
    if st.since < 5000.0 {
        return;
    }
    let mut f = std::mem::take(&mut st.frames);
    st.since = 0.0;
    let n = f.len().max(1);
    let avg = f.iter().sum::<f64>() / n as f64;
    f.sort_by(|a, b| a.total_cmp(b));
    let p99 = f[(n * 99 / 100).min(n - 1)];
    let worst = f.last().copied().unwrap_or(0.0);
    let spikes = f.iter().filter(|&&x| x > 25.0).count();
    let mut out = format!(
        "PROF frames {n}: avg {avg:.2} ms ({:.0} fps), p99 {p99:.2}, worst {worst:.2}, >25ms {spikes}{}\n",
        1000.0 / avg.max(0.001),
        // (A menu or a message box: such a report says nothing about play.)
        match PAUSED.swap(0, Ordering::Relaxed) {
            0 => String::new(),
            p => format!(", PAUSED {p}"),
        }
    );
    out.push_str(&pace_report(&mut st.pace));
    let (reused, made, held) = bevy::render::renderer::bind_group_cache::take_stats();
    out.push_str(&format!(
        "PROF bindgroups: {:.1} reused, {:.1} created a frame, {held} held\n",
        reused as f32 / n.max(1) as f32,
        made as f32 / n.max(1) as f32
    ));
    // Heap allocations, every thread (alloc.rs).
    static LAST_ALLOC: Mutex<(u64, u64)> = Mutex::new((0, 0));
    if crate::alloc::counting() {
        let (a, b) = crate::alloc::totals();
        if let Ok(mut l) = LAST_ALLOC.lock() {
            out.push_str(&format!(
                "PROF allocs: {:.0} allocations a frame ({:.0} KB)\n",
                (a - l.0) as f64 / n as f64,
                (b - l.1) as f64 / n as f64 / 1024.0
            ));
            *l = (a, b);
        }
    }
    // Process memory and CPU (mi_process_info): resident / committed and how many cores' worth of CPU time.
    static LAST_PROC: Mutex<Option<crate::alloc::ProcInfo>> = Mutex::new(None);
    if let (Some(p), Ok(mut l)) = (crate::alloc::process(), LAST_PROC.lock()) {
        const MB: f64 = 1024.0 * 1024.0;
        let cores = l.map(|o| {
            let wall = p.elapsed_ms.saturating_sub(o.elapsed_ms).max(1) as f64;
            (
                p.user_ms.saturating_sub(o.user_ms) as f64 / wall,
                p.system_ms.saturating_sub(o.system_ms) as f64 / wall,
            )
        });
        out.push_str(&format!(
            "PROF memory: heap {:.0} MB live, resident {:.0} MB (peak {:.0}), committed {:.0} MB (peak {:.0}){}\n",
            crate::alloc::live_bytes() as f64 / MB,
            p.rss as f64 / MB,
            p.peak_rss as f64 / MB,
            p.commit as f64 / MB,
            p.peak_commit as f64 / MB,
            cores.map(|(u, s)| format!(", CPU {:.2} cores user + {:.2} system of {}", u, s,
                std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1))).unwrap_or_default()
        ));
        *l = Some(p);
    }
    if let Ok(mut g) = STATS.lock() {
        let mut v: Vec<(&'static str, (f64, u32, f64, u64))> = g.take().unwrap_or_default().into_iter().collect();
        v.sort_by(|a, b| b.1 .0.total_cmp(&a.1 .0));
        for (k, (tot, cnt, max, al)) in v.iter().take(30) {
            out.push_str(&format!("PROF   {k:<36} {:7.3} ms/frame  max {max:7.2}  calls {cnt}  allocs/frame {:.0}\n", tot / n as f64, *al as f64 / n as f64));
        }
        // The systems that allocate most (whatever their time).
        v.sort_by(|a, b| b.1 .3.cmp(&a.1 .3));
        for (k, (_, _, _, al)) in v.iter().take(15).filter(|x| x.1 .3 > 0) {
            out.push_str(&format!("PROF   alloc {k:<36} {:.1} allocations a frame\n", *al as f64 / n as f64));
        }
    }
    // RenderDiagnosticsPlugin: CPU and GPU time of each render pass.
    if let Some(d) = diags {
        let mut v: Vec<(String, f64)> = d
            .iter()
            .filter(|x| x.path().as_str().starts_with("render/"))
            .filter_map(|x| {
                // One path stands for a pass in every view that has it (the world, the weapon, a reflection), each a
                // measurement of its own: added up a frame, not averaged over them.
                let sum: f64 = x.measurements().map(|m| m.value).sum();
                let times: std::collections::HashSet<_> = x.measurements().map(|m| m.time).collect();
                Some((x.path().as_str().to_string(), sum / times.len().max(1) as f64))
            })
            .filter(|(p, _)| p.ends_with("elapsed_gpu") || p.ends_with("elapsed_cpu"))
            .collect();
        v.sort_by(|a, b| b.1.total_cmp(&a.1));
        let gpu: f64 = v.iter().filter(|(p, _)| p.ends_with("elapsed_gpu") && !p.contains("auxiliary_views/")).map(|x| x.1).sum();
        out.push_str(&format!("PROF gpu total: about {gpu:.2} ms a frame in timed passes\n"));
        for (p, ms) in v.iter().take(30) {
            out.push_str(&format!("PROF   gpu {p:<60} {ms:7.3} ms\n"));
        }
    }
    print!("{out}");
    dump_spans(n);
    static REPORTS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let nrep = REPORTS.fetch_add(1, Ordering::Relaxed) + 1;
    timeline_report(nrep);
    if nrep % 6 == 3 {
        crate::alloc::heap_report("in play");
    }
}

/// With DXVIEW_PROF set: Bevy's per-pass render timings (CPU and GPU).
pub struct ProfRenderPlugins;

impl bevy::app::Plugin for ProfRenderPlugins {
    fn build(&self, app: &mut bevy::app::App) {
        if env_on!("DXVIEW_PROF") {
            app.add_plugins(bevy::render::diagnostic::RenderDiagnosticsPlugin);
            if let Some(render) = app.get_sub_app_mut(bevy::render::RenderApp) {
                use bevy::prelude::IntoScheduleConfigs;
                render.add_systems(
                    bevy::render::Render,
                    (draw_count_system, gpu_memory_system)
                        .in_set(bevy::render::RenderSystems::Cleanup)
                        .before(bevy::render::RenderSystems::PostCleanup),
                );
            }
        }
    }
}

/// Draw calls per render phase, summed over views: multi-draw sets (one indirect call each), batchable bins (one
/// call each) and unbatchable meshes (one call each). Printed every 300 frames as "PROF draws".
#[allow(clippy::type_complexity)]
fn draw_count_system(
    opaque: Option<bevy::prelude::Res<bevy::render::render_phase::ViewBinnedRenderPhases<bevy::core_pipeline::core_3d::Opaque3d>>>,
    mask: Option<bevy::prelude::Res<bevy::render::render_phase::ViewBinnedRenderPhases<bevy::core_pipeline::core_3d::AlphaMask3d>>>,
    pre: Option<bevy::prelude::Res<bevy::render::render_phase::ViewBinnedRenderPhases<bevy::core_pipeline::prepass::Opaque3dPrepass>>>,
    pre_mask: Option<bevy::prelude::Res<bevy::render::render_phase::ViewBinnedRenderPhases<bevy::core_pipeline::prepass::AlphaMask3dPrepass>>>,
    shadow: Option<bevy::prelude::Res<bevy::render::render_phase::ViewBinnedRenderPhases<bevy::pbr::Shadow>>>,
    transparent: Option<bevy::prelude::Res<bevy::render::render_phase::ViewSortedRenderPhases<bevy::core_pipeline::core_3d::Transparent3d>>>,
    mut frame: bevy::prelude::Local<u32>,
) {
    *frame += 1;
    if *frame % 300 != 150 {
        return;
    }
    fn binned<B: bevy::render::render_phase::BinnedPhaseItem>(
        name: &str,
        p: &Option<bevy::prelude::Res<bevy::render::render_phase::ViewBinnedRenderPhases<B>>>,
    ) -> usize {
        let Some(p) = p else { return 0 };
        let (mut views, mut multi, mut batch, mut unb) = (0, 0, 0, 0);
        for ph in p.0.values() {
            let n = ph.multidrawable_meshes.len() + ph.batchable_meshes.len() + ph.unbatchable_meshes.len();
            if n == 0 {
                continue;
            }
            views += 1;
            multi += ph.multidrawable_meshes.len();
            batch += ph.batchable_meshes.len();
            unb += ph.unbatchable_meshes.values().map(|u| u.entities.len()).sum::<usize>();
        }
        println!("PROF draws {name}: {views} views, {multi} multi-draw sets, {batch} batchable bins, {unb} unbatchable meshes");
        multi + batch + unb
    }
    let mut total = 0;
    total += binned("opaque", &opaque);
    total += binned("alpha-mask", &mask);
    total += binned("prepass", &pre);
    total += binned("prepass-mask", &pre_mask);
    total += binned("shadow", &shadow);
    if let Some(t) = &transparent {
        let (views, items) = t.0.values().fold((0, 0), |(v, i), ph| (v + (!ph.items.is_empty()) as usize, i + ph.items.len()));
        println!("PROF draws transparent: {views} views, {items} items (sorted, one call each unless batched)");
        total += items;
    }
    println!("PROF draws total: about {total} draw calls a frame");
}

/// GPU memory every 300 frames: the device allocator's report (allocated / reserved, biggest allocations by label)
/// and a census of the textures Bevy holds (theoretical size by format, mips and layers), as "PROF gpu-mem".
fn gpu_memory_system(
    device: bevy::prelude::Res<bevy::render::renderer::RenderDevice>,
    images: bevy::prelude::Res<bevy::render::render_asset::RenderAssets<bevy::render::texture::GpuImage>>,
    mut frame: bevy::prelude::Local<u32>,
) {
    *frame += 1;
    if *frame % 300 != 160 {
        return;
    }
    const MB: f64 = 1024.0 * 1024.0;
    if let Some(r) = device.wgpu_device().generate_allocator_report() {
        println!(
            "PROF gpu-mem: allocator {:.0} MB in use, {:.0} MB reserved, {} allocations, {} blocks",
            r.total_allocated_bytes as f64 / MB,
            r.total_reserved_bytes as f64 / MB,
            r.allocations.len(),
            r.blocks.len()
        );
        let mut by: HashMap<String, (u64, u32)> = HashMap::new();
        for a in &r.allocations {
            let e = by.entry(a.name.clone()).or_default();
            e.0 += a.size;
            e.1 += 1;
        }
        let mut v: Vec<_> = by.into_iter().collect();
        v.sort_by(|a, b| b.1 .0.cmp(&a.1 .0));
        for (k, (b, n)) in v.iter().take(16) {
            println!("PROF   gpu-mem {:<48} {:8.1} MB  x{n}", if k.is_empty() { "(unlabelled)" } else { k }, *b as f64 / MB);
        }
        // By number too: small buffers that are never let go don't show in the megabytes.
        v.sort_by(|a, b| b.1 .1.cmp(&a.1 .1));
        for (k, (b, n)) in v.iter().take(12) {
            println!("PROF   gpu-count {:<46} x{n:<6} {:8.3} MB", if k.is_empty() { "(unlabelled)" } else { k }, *b as f64 / MB);
        }
    } else {
        println!("PROF gpu-mem: no allocator report on this backend");
    }
    let (mut tex, mut count, mut biggest) = (0u64, 0usize, Vec::new());
    for (_, g) in images.iter() {
        let d = &g.texture_descriptor;
        let mut bytes = 0u64;
        for m in 0..d.mip_level_count {
            let e = d.mip_level_size(m).unwrap_or(d.size);
            bytes += d.format.theoretical_memory_footprint(e);
        }
        tex += bytes;
        count += 1;
        biggest.push((bytes, d.size.width, d.size.height, d.size.depth_or_array_layers, d.format));
    }
    biggest.sort_by(|a, b| b.0.cmp(&a.0));
    println!("PROF gpu-mem: {count} images, {:.0} MB of texels", tex as f64 / MB);
    for (b, w, h, l, f) in biggest.iter().take(8) {
        println!("PROF   gpu-mem image {w}x{h}x{l} {f:?} {:.1} MB", *b as f64 / MB);
    }
}

pub fn render_plugins() -> ProfRenderPlugins {
    ProfRenderPlugins
}

// ---- Phase timing: where the frame goes outside our own systems ----------------------------------------------

use bevy::ecs::schedule::ScheduleLabel;

#[derive(ScheduleLabel, Clone, Debug, PartialEq, Eq, Hash)]
struct MarkA;
#[derive(ScheduleLabel, Clone, Debug, PartialEq, Eq, Hash)]
struct MarkB;
#[derive(ScheduleLabel, Clone, Debug, PartialEq, Eq, Hash)]
struct MarkC;
#[derive(ScheduleLabel, Clone, Debug, PartialEq, Eq, Hash)]
struct MarkD;

static MARK: Mutex<Option<Instant>> = Mutex::new(None);
static RMARK: Mutex<Option<Instant>> = Mutex::new(None);

fn add(name: &'static str, ms: f64) {
    if let Ok(mut g) = STATS.lock() {
        let e = g.get_or_insert_with(HashMap::new).entry(name).or_insert((0.0, 0, 0.0, 0));
        e.0 += ms;
        e.1 += 1;
        e.2 = e.2.max(ms);
    }
    if let Ok(mut p) = PACE.lock() {
        p.push((name, ms));
    }
}

fn lap(m: &Mutex<Option<Instant>>, name: Option<&'static str>) {
    let now = Instant::now();
    if let Ok(mut g) = m.lock() {
        if let (Some(n), Some(t)) = (name, *g) {
            add(n, (now - t).as_secs_f64() * 1000.0);
        }
        *g = Some(now);
    }
}

fn mark_a() {
    lap(&MARK, Some("~phase: outside main update (extract/present/winit)"));
}
fn mark_b() {
    lap(&MARK, Some("~phase: main First..Update"));
}
fn mark_c() {
    lap(&MARK, Some("~phase: main PostUpdate"));
}
fn mark_d() {
    lap(&MARK, Some("~phase: main Last"));
}
fn r0() {
    lap(&RMARK, None);
}
fn r1() {
    lap(&RMARK, Some("~render: extract cmds + prepare assets/meshes"));
}
fn r2() {
    lap(&RMARK, Some("~render: views + specialize"));
}
fn r3() {
    lap(&RMARK, Some("~render: queue"));
}
fn r4() {
    lap(&RMARK, Some("~render: sort + prepare (batching, bind groups)"));
}
fn r5() {
    lap(&RMARK, Some("~render: graph (encode + submit)"));
}
fn r6() {
    lap(&RMARK, Some("~render: cleanup"));
}

/// With DXVIEW_PROF set: time the main schedule phases and the render world's stages.
pub struct ProfPhasePlugin;

impl bevy::app::Plugin for ProfPhasePlugin {
    fn build(&self, app: &mut bevy::app::App) {
        if !env_on!("DXVIEW_PROF") {
            return;
        }
        use bevy::app::{Last, MainScheduleOrder, PostUpdate, Update};
        use bevy::prelude::IntoScheduleConfigs;
        app.add_systems(MarkA, mark_a)
            .add_systems(MarkB, mark_b)
            .add_systems(MarkC, mark_c)
            .add_systems(MarkD, mark_d);
        {
            let mut order = app.world_mut().resource_mut::<MainScheduleOrder>();
            order.labels.insert(0, MarkA.intern());
            order.insert_after(Update, MarkB);
            order.insert_after(PostUpdate, MarkC);
            order.insert_after(Last, MarkD);
        }
        use bevy::render::{Render, RenderApp, RenderSystems as S};
        if let Some(r) = app.get_sub_app_mut(RenderApp) {
            r.add_systems(
                Render,
                (
                    r0.in_set(S::ExtractCommands),
                    r1.after(S::PrepareMeshes).before(S::CreateViews),
                    r2.after(S::PrepareViews).before(S::Queue),
                    r3.after(S::Queue).before(S::PhaseSort),
                    r4.after(S::Prepare).before(S::Render),
                    r5.after(S::Render).before(S::Cleanup),
                    r6.in_set(S::PostCleanup),
                ),
            );
        }
    }
}

// ---- Scene statistics: what the renderer is being asked to do --------------------------------------------------

#[derive(Default)]
pub struct SceneStats {
    frames: u32,
    mesh_mod: u64,
    mesh_bytes: u64,
    img_mod: u64,
    img_bytes: u64,
    mat_mod: u64,
    since: f64,
    last: Option<Instant>,
}

/// With DXVIEW_PROF set: every 20 seconds, what the main world keeps on the CPU side - images still holding their
/// pixels and meshes' attribute / index bytes (assets made RENDER_WORLD-only have none here), biggest first.
pub fn cpu_asset_report_system(
    images: bevy::prelude::Res<bevy::prelude::Assets<bevy::prelude::Image>>,
    meshes: bevy::prelude::Res<bevy::prelude::Assets<bevy::prelude::Mesh>>,
    mut last: bevy::prelude::Local<Option<Instant>>,
) {
    if !on() {
        return;
    }
    // First after 20 s (assets made RENDER_WORLD-only give their data up when first extracted).
    let t0 = *last.get_or_insert_with(Instant::now);
    if t0.elapsed().as_secs_f32() < 20.0 {
        return;
    }
    *last = Some(Instant::now());
    const MB: f64 = 1024.0 * 1024.0;
    let (mut ib, mut ic, mut big) = (0usize, 0usize, Vec::new());
    for (_, im) in images.iter() {
        if let Some(d) = &im.data {
            ib += d.len();
            ic += 1;
            big.push((d.len(), im.texture_descriptor.size.width, im.texture_descriptor.size.height));
        }
    }
    big.sort_by(|a, b| b.0.cmp(&a.0));
    let (mut mb, mut mc, mut mbig) = (0usize, 0usize, Vec::new());
    for (id, m) in meshes.iter() {
        // Extracted RENDER_WORLD-only meshes have no data here (and panic on the plain accessors).
        let Ok(attrs) = m.try_attributes() else { continue };
        let mut b = 0usize;
        for (_, v) in attrs {
            b += v.get_bytes().len();
        }
        if let Ok(Some(i)) = m.try_indices_option() {
            b += match i {
                bevy::mesh::Indices::U16(v) => v.len() * 2,
                bevy::mesh::Indices::U32(v) => v.len() * 4,
            };
        }
        if b > 0 {
            mb += b;
            mc += 1;
            mbig.push((b, verts(m), id));
        }
    }
    mbig.sort_by(|a, b| b.0.cmp(&a.0));
    println!(
        "PROF cpu-assets: {ic} of {} images keep pixels ({:.1} MB), {mc} of {} meshes keep data ({:.1} MB)",
        images.len(),
        ib as f64 / MB,
        meshes.len(),
        mb as f64 / MB
    );
    for (b, w, h) in big.iter().take(6) {
        println!("PROF   cpu-assets image {w}x{h} {:.2} MB", *b as f64 / MB);
    }
    for (b, v, id) in mbig.iter().take(8) {
        println!("PROF   cpu-assets mesh {id:?} {v} verts {:.2} MB", *b as f64 / MB);
    }
}

/// With DXVIEW_PROF set: every five seconds, every active camera (order, target, its components) - each one is a
/// whole render of its layers.
pub fn camera_report_system(world: &mut bevy::prelude::World) {
    if !on() {
        return;
    }
    static LAST: Mutex<Option<Instant>> = Mutex::new(None);
    {
        let mut g = LAST.lock().unwrap_or_else(|e| e.into_inner());
        if g.is_some_and(|t| t.elapsed().as_secs_f32() < 5.0) {
            return;
        }
        *g = Some(Instant::now());
    }
    let mut q = world.query::<(bevy::prelude::Entity, &bevy::prelude::Camera)>();
    let cams: Vec<(bevy::prelude::Entity, bool, isize)> = q.iter(world).map(|(e, c)| (e, c.is_active, c.order)).collect();
    let active = cams.iter().filter(|c| c.1).count();
    println!("PROF cameras: {} ({} active)", cams.len(), active);
    for (e, act, order) in cams {
        if !act {
            continue;
        }
        let r = world.entity(e);
        let mut names: Vec<String> = Vec::new();
        macro_rules! tag {
            ($t:ty, $n:expr) => {
                if r.contains::<$t>() {
                    names.push($n.to_string());
                }
            };
        }
        tag!(crate::FlyCam, "FlyCam");
        tag!(crate::SkyCam, "SkyCam");
        tag!(crate::weapons::ViewModelCam, "ViewModel");
        tag!(crate::computers::FeedCam, "Feed");
        tag!(crate::augdisplay::AugViewCam, "AugView");
        tag!(crate::augdisplay::HeatCam, "Heat");
        tag!(crate::diegetic::DgCam, "Diegetic");
        tag!(crate::outfit_view::OutfitCam, "Outfit");
        if let Some(m) = r.get::<crate::mirror::MirrorCam>() {
            names.push(format!("Mirror{}{}", m.0, if m.1 { "sky" } else { "world" }));
        }
        tag!(bevy::prelude::Camera2d, "2d");
        println!("PROF   cam {e} order {order}: {}", names.join(" "));
    }
}

/// With DXVIEW_PROF set: every five seconds, the entity / draw / material counts and the per-frame asset
/// re-uploads (modified meshes, images and materials), which is what the render world's time scales with.
pub fn scene_stats_system(
    mut st: bevy::prelude::Local<SceneStats>,
    mut mesh_ev: bevy::prelude::MessageReader<bevy::asset::AssetEvent<bevy::prelude::Mesh>>,
    mut img_ev: bevy::prelude::MessageReader<bevy::asset::AssetEvent<bevy::prelude::Image>>,
    mut mat_ev: bevy::prelude::MessageReader<bevy::asset::AssetEvent<bevy::prelude::StandardMaterial>>,
    meshes: bevy::prelude::Res<bevy::prelude::Assets<bevy::prelude::Mesh>>,
    images: bevy::prelude::Res<bevy::prelude::Assets<bevy::prelude::Image>>,
    mats: bevy::prelude::Res<bevy::prelude::Assets<bevy::prelude::StandardMaterial>>,
    draws: bevy::prelude::Query<(
        &bevy::prelude::Mesh3d,
        Option<&bevy::prelude::MeshMaterial3d<bevy::prelude::StandardMaterial>>,
        &bevy::prelude::ViewVisibility,
    )>,
    ents: bevy::prelude::Query<bevy::prelude::Entity>,
    ui: bevy::prelude::Query<&bevy::prelude::Node>,
    lights: bevy::prelude::Query<(), bevy::prelude::Or<(bevy::prelude::With<bevy::prelude::PointLight>, bevy::prelude::With<bevy::prelude::SpotLight>)>>,
    batches: bevy::prelude::Query<(&crate::batches::StaticBatch, &bevy::prelude::ViewVisibility)>,
) {
    use bevy::asset::AssetEvent;
    if !ON.load(Ordering::Relaxed) {
        return;
    }
    st.frames += 1;
    let mut mesh_ids = Vec::new();
    for e in mesh_ev.read() {
        if let AssetEvent::Modified { id } = e {
            st.mesh_mod += 1;
            mesh_ids.push(*id);
            if let Some(m) = meshes.get(*id) {
                st.mesh_bytes += verts(m) as u64 * 48;
            }
        }
    }
    for e in img_ev.read() {
        if let AssetEvent::Modified { id } = e {
            st.img_mod += 1;
            if let Some(i) = images.get(*id) {
                st.img_bytes += i.data.as_ref().map_or(0, |d| d.len()) as u64;
            }
        }
    }
    let mut mat_ids = Vec::new();
    for e in mat_ev.read() {
        if let AssetEvent::Modified { id } = e {
            st.mat_mod += 1;
            mat_ids.push(*id);
        }
    }
    if let Ok(mut m) = MODIFIED.lock() {
        *m = (mesh_ids, mat_ids);
    }
    let now = Instant::now();
    if let Some(l) = st.last {
        st.since += (now - l).as_secs_f64();
    }
    st.last = Some(now);
    if st.since < 5.0 {
        return;
    }
    let f = st.frames.max(1) as f64;
    let (mut n, mut vis) = (0, 0);
    let mut vis_mats = std::collections::HashSet::new();
    let mut vis_meshes = std::collections::HashSet::new();
    for (m, mat, v) in &draws {
        n += 1;
        if v.get() {
            vis += 1;
            vis_meshes.insert(m.0.id());
            if let Some(mat) = mat {
                vis_mats.insert(mat.0.id());
            }
        }
    }
    println!(
        "PROF scene: {} entities, {} ui nodes, {} lights, {n} mesh draws ({vis} visible, {} distinct meshes, {} distinct materials); assets {} meshes {} images {} materials",
        ents.iter().count(),
        ui.iter().count(),
        lights.iter().count(),
        vis_meshes.len(),
        vis_mats.len(),
        meshes.len(),
        images.len(),
        mats.len()
    );
    let (made, compiling, stuck) = crate::remaster::pipeline_stats();
    println!("PROF pipelines: {made} made, {compiling} compiling, {stuck} stuck in the queue{}", if stuck > 0 { format!(": {}", crate::remaster::stuck_labels()) } else { String::new() });
    // Lean Rendering's batches (batches.rs): each draws many parts that are out of the counts above.
    let (left, rebuilt) = crate::batches::churn();
    if !batches.is_empty() || left > 0 {
        let (mut n_b, mut vis_b, mut parts, mut vis_parts) = (0, 0, 0, 0);
        for (b, v) in &batches {
            n_b += 1;
            parts += b.members.len();
            if v.get() {
                vis_b += 1;
                vis_parts += b.members.len();
            }
        }
        println!(
            "PROF batches: {n_b} ({vis_b} visible) drawing {parts} parts ({vis_parts} in the visible ones); {left} parts left their batch and {rebuilt} batches were rebuilt since the map was batched"
        );
    }
    println!(
        "PROF uploads/frame: {:.1} meshes ({:.0} KB), {:.1} images ({:.0} KB), {:.1} materials",
        st.mesh_mod as f64 / f,
        st.mesh_bytes as f64 / f / 1024.0,
        st.img_mod as f64 / f,
        st.img_bytes as f64 / f / 1024.0,
        st.mat_mod as f64 / f
    );
    *st = SceneStats { last: st.last, ..Default::default() };
}

// ---- A/B runs: DXVIEW_PROF_AB=1 cycles configurations so one profile run compares them --------------------------

/// Frames the game stood still in since the last report (counted by actors.rs `animate`).
pub static PAUSED: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
pub static NO_POSE: AtomicBool = AtomicBool::new(false);

/// 0-20 s warm-up as is; then 10 s each: vsync, vsync without vertex posing, no vsync, no vsync without posing.
pub fn prof_ab_system(
    time: bevy::prelude::Res<bevy::prelude::Time<bevy::prelude::Real>>,
    mut win: bevy::prelude::Query<&mut bevy::prelude::Window>,
    mut phase: bevy::prelude::Local<i32>,
) {
    if !env_on!("DXVIEW_PROF_AB") {
        return;
    }
    let t = time.elapsed_secs();
    let p = if t < 20.0 { 0 } else { (((t - 20.0) / 10.0) as i32 + 1).min(5) };
    if p == *phase {
        return;
    }
    *phase = p;
    let (vsync, pose) = match p {
        1 => (true, true),
        2 => (true, false),
        3 => (false, true),
        4 => (false, false),
        _ => (true, true),
    };
    NO_POSE.store(!pose, Ordering::Relaxed);
    for mut w in &mut win {
        w.present_mode = if vsync {
            bevy::window::PresentMode::AutoVsync
        } else {
            bevy::window::PresentMode::AutoNoVsync
        };
    }
    println!("PROF AB phase {p}: vsync {vsync}, posing {pose}");
}

// ---- Feature costs: DXVIEW_PROF_FEATURES=1 switches each Modern look feature off in turn and times the frames -----

/// The look features measured, with the value each is restored to.
const FEATURES: [&str; 27] = [
    "RealtimeShadows", "AmbientOcclusion", "ModernWater", "LightShafts", "Clouds", "Weather", "Bloom", "FogVolumes",
    "AtmosphericFog", "SoftShadows", "Skyline", "LightHalos", "EnhancedFX", "ModernCoronas", "FlashlightCone", "HQAudio",
    "Grass", "Trees", "SkeletalCharacters", "FirstPersonBody", "CoatCloth", "AugGlows", "MaterialSheen",
    "EmissiveSurfaces", "SoundOcclusion", "SmarterAI", "AlertIndicators",
];

/// 20 s as set up, then per feature: 3 s to settle (pipelines), 5 s timed with that one feature off; a baseline (all
/// as set up) before the first and after the last. Prints "PROF FEATURE <name> off: avg X ms (base Y ms)" and exits.
pub fn prof_features_system(
    time: bevy::prelude::Res<bevy::prelude::Time<bevy::prelude::Real>>,
    mut st: bevy::prelude::Local<(i32, f32, f32, u32, Vec<(String, f32)>, f32)>,
    mut exit: bevy::prelude::MessageWriter<bevy::prelude::AppExit>,
) {
    if !env_on!("DXVIEW_PROF_FEATURES") {
        return;
    }
    let (phase, t_in, sum, n, saved, base) = &mut *st;
    let dt = time.delta_secs();
    let t = time.elapsed_secs();
    if *phase == 0 {
        if t < 20.0 {
            return;
        }
        *saved = FEATURES.iter().map(|k| (k.to_string(), crate::settings::get(k))).collect();
        *phase = 1;
        *t_in = 0.0;
        println!("PROF FEATURES start: {:?}", saved);
    }
    *t_in += dt;
    if *t_in > 3.0 {
        *sum += dt * 1000.0;
        *n += 1;
    }
    if *t_in < 8.0 {
        return;
    }
    // Phase 1 = baseline, 2.. = feature (phase - 2) off, last = baseline again.
    let avg = if *n > 0 { *sum / *n as f32 } else { 0.0 };
    let nf = FEATURES.len() as i32;
    if *phase == 1 {
        *base = avg;
        println!("PROF FEATURE baseline: avg {avg:.2} ms ({:.0} fps)", 1000.0 / avg.max(0.01));
    } else if *phase <= nf + 1 {
        let k = FEATURES[(*phase - 2) as usize];
        let was = saved.iter().find(|s| s.0 == k).map_or(0.0, |s| s.1);
        if was > 0.0 {
            println!("PROF FEATURE {k} off: avg {avg:.2} ms ({:.0} fps), saves {:.2} ms", 1000.0 / avg.max(0.01), *base - avg);
        }
        crate::settings::set(k, was);
    } else {
        println!("PROF FEATURE baseline again: avg {avg:.2} ms ({:.0} fps)", 1000.0 / avg.max(0.01));
        exit.write(bevy::prelude::AppExit::Success);
        return;
    }
    *phase += 1;
    *t_in = 0.0;
    *sum = 0.0;
    *n = 0;
    // Skip features that are already off.
    while *phase >= 2 && *phase <= nf + 1 {
        let k = FEATURES[(*phase - 2) as usize];
        if saved.iter().find(|s| s.0 == k).map_or(0.0, |s| s.1) > 0.0 {
            crate::settings::set(k, 0.0);
            break;
        }
        *phase += 1;
    }
}

// ---- Span totals: with the `spans` feature, every Bevy span (systems, render nodes, submit, present) ------------

use bevy::log::tracing_subscriber::{layer::Context, registry::LookupSpan, Layer};
use bevy::log::tracing::{span, Subscriber};

static SPANS: Mutex<Option<HashMap<String, (f64, u64)>>> = Mutex::new(None);
/// Exclusive time (the span's own work, minus spans nested inside it on the same thread) by (thread kind, name):
/// a system waiting on a parallel loop runs other systems' tasks meanwhile, so inclusive times overlap and add up
/// to more than the frame. Thread kinds: main, render, worker.
/// (exclusive ms, exclusive heap allocations) - alloc.rs counts them while profiling.
static EXCL: Mutex<Option<HashMap<(&'static str, String), (f64, u64)>>> = Mutex::new(None);

/// DXVIEW_PROF_TIMELINE=1: one frame's spans on every thread, in order (0 off, 1 armed - starts with the next
/// frame, 2 capturing, 3 captured - printed by the next report).
static TL_STATE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
static TL_START: Mutex<Option<Instant>> = Mutex::new(None);
/// (thread number, thread kind, name, start ms from the frame's start, duration ms, depth)
static TL: Mutex<Vec<(u32, &'static str, String, f64, f64, usize)>> = Mutex::new(Vec::new());
static TL_NEXT_TID: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

thread_local! {
    static TID: u32 = TL_NEXT_TID.fetch_add(1, Ordering::Relaxed);
    /// Open spans on this thread: time and allocations in spans nested inside each (and the profiler's own
    /// bookkeeping, kept out of the counts), and the thread's allocation count when the span started.
    static NEST: std::cell::RefCell<Vec<(f64, u64, u64)>> = const { std::cell::RefCell::new(Vec::new()) };
    /// The render thread is unnamed: it's the one that enters Bevy's "render thread" span.
    static KIND: std::cell::Cell<&'static str> = std::cell::Cell::new(match std::thread::current().name() {
        Some("main") => "main",
        _ => "worker",
    });
}

struct SpanName(String);
struct SpanStart(Instant);

struct NameVisitor<'a>(&'a mut String);
impl bevy::log::tracing::field::Visit for NameVisitor<'_> {
    fn record_str(&mut self, f: &bevy::log::tracing::field::Field, v: &str) {
        if f.name() == "name" {
            self.0.push(' ');
            self.0.push_str(v);
        } else if f.name() == "camera" {
            // "Camera 3 (12v0)" -> "Camera 3"; "Auxiliary View 40v0" (a shadow map face) -> "Auxiliary View".
            let t = v.split(" (").next().unwrap_or(v);
            self.0.push(' ');
            self.0.push_str(if t.starts_with("Auxiliary") { "Auxiliary View" } else { t });
        }
    }
    fn record_debug(&mut self, f: &bevy::log::tracing::field::Field, v: &dyn std::fmt::Debug) {
        if f.name() == "name" {
            self.0.push_str(&format!(" {v:?}"));
        } else if f.name() == "camera" {
            // "Camera 3 (12v0)" -> "Camera 3"; "Auxiliary View 40v0" (a shadow map face) -> "Auxiliary View".
            let t = format!("{v:?}");
            let t = t.split(" (").next().unwrap_or(&t);
            let t = if t.starts_with("Auxiliary") { "Auxiliary View" } else { t };
            self.0.push(' ');
            self.0.push_str(t);
        }
    }
}

struct SpanTotals;

impl<S: Subscriber + for<'a> LookupSpan<'a>> Layer<S> for SpanTotals {
    fn on_new_span(&self, attrs: &span::Attributes<'_>, id: &span::Id, ctx: Context<'_, S>) {
        let a0 = crate::alloc::thread_count();
        let mut name = attrs.metadata().name().to_string();
        attrs.record(&mut NameVisitor(&mut name));
        if let Some(s) = ctx.span(id) {
            s.extensions_mut().insert(SpanName(name));
        }
        overhead(a0);
    }
    fn on_enter(&self, id: &span::Id, ctx: Context<'_, S>) {
        let a0 = crate::alloc::thread_count();
        if let Some(s) = ctx.span(id) {
            if s.extensions().get::<SpanName>().is_some_and(|n| n.0 == "render thread") {
                KIND.with(|k| k.set("render"));
            }
            // A frame starts with the main thread's "update" span.
            if TL_STATE.load(Ordering::Relaxed) == 1
                && KIND.with(|k| k.get()) == "main"
                && s.extensions().get::<SpanName>().is_some_and(|n| n.0 == "update")
            {
                if let Ok(mut t) = TL_START.lock() {
                    *t = Some(Instant::now());
                }
                TL_STATE.store(2, Ordering::Relaxed);
            }
            s.extensions_mut().replace(SpanStart(Instant::now()));
        }
        overhead(a0);
        NEST.with(|n| n.borrow_mut().push((0.0, 0, crate::alloc::thread_count())));
    }
    fn on_exit(&self, id: &span::Id, ctx: Context<'_, S>) {
        let a_end = crate::alloc::thread_count();
        let (nested, nested_a, a_start) = NEST.with(|n| n.borrow_mut().pop()).unwrap_or((0.0, 0, a_end));
        let own_allocs = a_end.saturating_sub(a_start).saturating_sub(nested_a);
        let Some(s) = ctx.span(id) else { return };
        let ext = s.extensions();
        let (Some(st), Some(n)) = (ext.get::<SpanStart>(), ext.get::<SpanName>()) else { return };
        let ms = st.0.elapsed().as_secs_f64() * 1000.0;
        NEST.with(|v| {
            if let Some(parent) = v.borrow_mut().last_mut() {
                parent.0 += ms;
            }
        });
        let kind = KIND.with(|k| k.get());
        if TL_STATE.load(Ordering::Relaxed) == 2 {
            let start = TL_START.lock().ok().and_then(|t| *t);
            if let Some(t0) = start {
                let depth = NEST.with(|v| v.borrow().len());
                let at = st.0.saturating_duration_since(t0).as_secs_f64() * 1000.0;
                if ms >= 0.02 || depth <= 2 {
                    if let Ok(mut tl) = TL.lock() {
                        tl.push((TID.with(|t| *t), kind, n.0.clone(), at, ms, depth));
                    }
                }
            }
            if kind == "main" && n.0 == "update" {
                TL_STATE.store(3, Ordering::Relaxed);
            }
        }
        if let Ok(mut g) = EXCL.lock() {
            let e = g.get_or_insert_with(HashMap::new).entry((kind, n.0.clone())).or_insert((0.0, 0));
            e.0 += (ms - nested).max(0.0);
            e.1 += own_allocs;
        }
        if let Ok(mut g) = SPANS.lock() {
            let e = g.get_or_insert_with(HashMap::new).entry(n.0.clone()).or_insert((0.0, 0));
            e.0 += ms;
            e.1 += 1;
        }
        drop(ext);
        // The whole span (its own allocations, its children's and this bookkeeping) is nested time for its parent.
        let total = crate::alloc::thread_count().saturating_sub(a_start);
        NEST.with(|v| {
            if let Some(parent) = v.borrow_mut().last_mut() {
                parent.1 += total;
            }
        });
    }
}

/// The profiler's own allocations in a span callback count as nested for the open span (left out of its count).
fn overhead(a0: u64) {
    let d = crate::alloc::thread_count().saturating_sub(a0);
    NEST.with(|v| {
        if let Some(parent) = v.borrow_mut().last_mut() {
            parent.1 += d;
        }
    });
}

/// LogPlugin::custom_layer: the span totals layer when profiling (it only sees spans with the `spans` feature).
pub fn span_layer(_app: &mut bevy::app::App) -> Option<bevy::log::BoxedLayer> {
    env_on!("DXVIEW_PROF").then(|| Box::new(SpanTotals) as bevy::log::BoxedLayer)
}

/// Print a captured frame timeline (DXVIEW_PROF_TIMELINE) and arm the next capture: the 2nd and 4th reports.
fn timeline_report(reports: u32) {
    if !env_on!("DXVIEW_PROF_TIMELINE") {
        return;
    }
    if TL_STATE.load(Ordering::Relaxed) == 3 {
        let mut v = TL.lock().map(|mut t| std::mem::take(&mut *t)).unwrap_or_default();
        v.sort_by(|a, b| a.0.cmp(&b.0).then(a.3.total_cmp(&b.3)));
        println!("PROF TIMELINE one frame: thread, start ms, duration ms, span (indented by depth)");
        for (tid, kind, name, at, ms, depth) in &v {
            let name: String = name.chars().take(100).collect();
            println!("TL t{tid:<2} {kind:<6} {at:8.3} {ms:7.3} {}{name}", "  ".repeat(depth.saturating_sub(1).min(12)));
        }
        TL_STATE.store(0, Ordering::Relaxed);
    }
    if reports == 2 || reports == 4 {
        if let Ok(mut t) = TL.lock() {
            t.clear();
        }
        TL_STATE.store(1, Ordering::Relaxed);
    }
}

/// Print the heaviest spans of the last report window (ms per frame over `frames` frames).
pub fn dump_spans(frames: usize) {
    let Ok(mut g) = SPANS.lock() else { return };
    let mut v: Vec<(String, (f64, u64))> = g.take().unwrap_or_default().into_iter().collect();
    v.sort_by(|a, b| b.1 .0.total_cmp(&a.1 .0));
    // (DXVIEW_PROF_ALL=1: every span, to add up what a plugin's systems cost.)
    for (k, (tot, n)) in v.iter().take(if env_on!("DXVIEW_PROF_ALL") { usize::MAX } else { 60 }) {
        let k: String = k.chars().take(90).collect();
        println!("PROF span {:7.3} ms/frame  x{:<6} {k}", tot / frames.max(1) as f64, n / frames.max(1) as u64);
    }
    drop(g);
    // Exclusive time per thread kind: what each thread really spent on what.
    let Ok(mut g) = EXCL.lock() else { return };
    let all: Vec<((&'static str, String), (f64, u64))> = g.take().unwrap_or_default().into_iter().collect();
    let f = frames.max(1) as f64;
    for kind in ["main", "render", "worker"] {
        let mut v: Vec<&((&'static str, String), (f64, u64))> = all.iter().filter(|e| e.0 .0 == kind).collect();
        v.sort_by(|a, b| b.1 .0.total_cmp(&a.1 .0));
        let sum: f64 = v.iter().map(|e| e.1 .0).sum();
        let sum_a: u64 = v.iter().map(|e| e.1 .1).sum();
        println!("PROF excl {kind}: {:.3} ms/frame in spans, {:.0} allocations a frame", sum / f, sum_a as f64 / f);
        for e in v.iter().take(if kind == "worker" { 25 } else { 45 }) {
            let k: String = e.0 .1.chars().take(90).collect();
            println!("PROF excl {kind} {:7.3} ms/frame  {:7.0} allocs  {k}", e.1 .0 / f, e.1 .1 as f64 / f);
        }
    }
    // Who allocates most, every thread.
    let mut v: Vec<&((&'static str, String), (f64, u64))> = all.iter().collect();
    v.sort_by(|a, b| b.1 .1.cmp(&a.1 .1));
    for e in v.iter().take(40) {
        let k: String = e.0 .1.chars().take(90).collect();
        println!("PROF excl-alloc {:<6} {:8.0} allocs/frame  {k}", e.0 .0, e.1 .1 as f64 / f);
    }
}

/// Developer aid: `DXVIEW_MESHLOG=1` - every five seconds, which kind of thing the re-uploaded meshes belong to
/// (by the components on the mesh entity's parent chain), to find who rewrites meshes every frame.
#[allow(clippy::type_complexity)]
pub fn mesh_owner_system(
    mut ev: bevy::prelude::MessageReader<bevy::asset::AssetEvent<bevy::prelude::Mesh>>,
    draws: bevy::prelude::Query<(bevy::prelude::Entity, &bevy::prelude::Mesh3d)>,
    parents: bevy::prelude::Query<&bevy::prelude::ChildOf>,
    kinds: bevy::prelude::Query<(
        bevy::prelude::Has<crate::ai::Npc>,
        bevy::prelude::Has<crate::actors::Deco>,
        bevy::prelude::Has<crate::weapons::ViewModelRoot>,
        bevy::prelude::Has<crate::ai::HeldRoot>,
        bevy::prelude::Has<crate::projectiles::Projectile>,
        bevy::prelude::Has<crate::particles::ParticleSprite>,
        bevy::prelude::Has<crate::actors::MeshActorRef>,
    )>,
    deco_names: bevy::prelude::Query<&crate::actors::Deco>,
    mut acc: bevy::prelude::Local<(HashMap<String, u32>, u32, Option<Instant>)>,
) {
    if !env_on!("DXVIEW_MESHLOG") {
        ev.clear();
        return;
    }
    let ids: std::collections::HashSet<bevy::asset::AssetId<bevy::prelude::Mesh>> = ev
        .read()
        .filter_map(|e| match e {
            bevy::asset::AssetEvent::Modified { id } => Some(*id),
            _ => None,
        })
        .collect();
    acc.1 += 1;
    if !ids.is_empty() {
        for (e, m) in &draws {
            if !ids.contains(&m.0.id()) {
                continue;
            }
            let mut kind = "other".to_string();
            let mut cur = Some(e);
            let mut depth = 0;
            while let Some(c) = cur {
                if let Ok((npc, deco, vm, held, proj, part, ma)) = kinds.get(c) {
                    let k = if vm { "view model" } else if held { "npc weapon" } else if npc { "pawn" } else if proj { "projectile" } else if part { "particle" } else if deco { "decoration" } else if ma { "mesh actor" } else { "" };
                    if !k.is_empty() {
                        let name = deco_names.get(c).map(|d| d.name.clone()).unwrap_or_default();
                        kind = format!("{k} (depth {depth}) {name}");
                        break;
                    }
                }
                cur = parents.get(c).ok().map(|p| p.parent());
                depth += 1;
            }
            *acc.0.entry(kind).or_default() += 1;
        }
    }
    let now = Instant::now();
    let last = *acc.2.get_or_insert(now);
    if (now - last).as_secs_f64() >= 5.0 {
        let f = acc.1.max(1) as f64;
        let mut v: Vec<_> = acc.0.iter().map(|(k, n)| (k.clone(), *n)).collect();
        v.sort_by(|a, b| b.1.cmp(&a.1));
        for (k, n) in v {
            println!("MESHLOG {k}: {:.1}/frame", n as f64 / f);
        }
        acc.0.clear();
        acc.1 = 0;
        acc.2 = Some(now);
    }
}

/// With DXVIEW_PROF: every five seconds, what Bevy's calculate_bounds works on - meshes still without an Aabb
/// (retried every frame) and the vertices of re-uploaded meshes whose Aabb it recomputes.
pub fn bounds_report_system(
    mut ev: bevy::prelude::MessageReader<bevy::asset::AssetEvent<bevy::prelude::Mesh>>,
    meshes: bevy::prelude::Res<bevy::prelude::Assets<bevy::prelude::Mesh>>,
    no_aabb: bevy::prelude::Query<
        &bevy::prelude::Mesh3d,
        (
            bevy::prelude::Without<bevy::camera::primitives::Aabb>,
            bevy::prelude::Without<bevy::camera::visibility::NoFrustumCulling>,
            bevy::prelude::Without<bevy::camera::visibility::NoAutoAabb>,
        ),
    >,
    bounded: bevy::prelude::Query<
        &bevy::prelude::Mesh3d,
        (
            bevy::prelude::With<bevy::camera::primitives::Aabb>,
            bevy::prelude::Without<bevy::camera::visibility::NoFrustumCulling>,
            bevy::prelude::Without<bevy::camera::visibility::NoAutoAabb>,
        ),
    >,
    mut acc: bevy::prelude::Local<(u64, u64, u32, Option<Instant>)>,
    // Exactly calculate_bounds' update filter: what Bevy re-bounds this frame.
    bevy_changed: bevy::prelude::Query<
        (bevy::prelude::Entity, &bevy::prelude::Mesh3d, Option<&bevy::prelude::Name>),
        (
            bevy::prelude::Or<(bevy::asset::prelude::AssetChanged<bevy::prelude::Mesh3d>, bevy::prelude::Changed<bevy::prelude::Mesh3d>)>,
            bevy::prelude::With<bevy::camera::primitives::Aabb>,
            bevy::prelude::Without<bevy::camera::visibility::NoFrustumCulling>,
            bevy::prelude::Without<bevy::camera::visibility::NoAutoAabb>,
        ),
    >,
    all_meshes: bevy::prelude::Query<(), bevy::prelude::With<bevy::prelude::Mesh3d>>,
    mut big: bevy::prelude::Local<(u64, u64, Vec<(u64, String)>)>,
) {
    if !on() {
        ev.clear();
        return;
    }
    for (e, m, name) in &bevy_changed {
        let v = meshes.get(&m.0).map_or(0, |m| verts(m) as u64);
        big.0 += 1;
        big.1 += v;
        if v > 2000 && big.2.len() < 6 && !big.2.iter().any(|x| x.0 == v) {
            big.2.push((v, format!("{e:?} {}", name.map(|n| n.as_str()).unwrap_or(""))));
        }
    }
    let ids: std::collections::HashSet<bevy::asset::AssetId<bevy::prelude::Mesh>> = ev
        .read()
        .filter_map(|e| match e {
            bevy::asset::AssetEvent::Modified { id } => Some(*id),
            _ => None,
        })
        .collect();
    acc.2 += 1;
    if !ids.is_empty() {
        for m in &bounded {
            if ids.contains(&m.0.id()) {
                acc.0 += 1;
                acc.1 += meshes.get(&m.0).map_or(0, |m| verts(m) as u64);
            }
        }
    }
    let now = Instant::now();
    if acc.3.is_none_or(|t| now.duration_since(t).as_secs_f32() >= 5.0) {
        let f = acc.2.max(1) as f64;
        println!(
            "PROF bounds: {} meshes without an Aabb (retried each frame); {:.1} re-bounded meshes / {:.0} verts per frame",
            no_aabb.iter().count(),
            acc.0 as f64 / f,
            acc.1 as f64 / f
        );
        println!(
            "PROF bounds (Bevy's filter): {:.1} meshes / {:.0} verts per frame of {} mesh entities; big: {:?}",
            big.0 as f64 / f,
            big.1 as f64 / f,
            all_meshes.iter().count(),
            big.2
        );
        *big = (0, 0, Vec::new());
        *acc = (0, 0, 0, Some(now));
    }
}

/// With DXVIEW_PROF: every 300 frames, the meshes seen this frame grouped by material type, alpha mode and the
/// game's own components on them ("PROF census"): what the draw calls are made of.
pub fn census_system(world: &mut bevy::prelude::World, mut frame: bevy::prelude::Local<u32>) {
    use bevy::prelude::*;
    if !ON.load(Ordering::Relaxed) {
        return;
    }
    *frame += 1;
    if *frame != 60 && *frame % 300 != 140 {
        return;
    }
    let mut q = world.query::<(Entity, &Mesh3d, &ViewVisibility)>();
    let ents: Vec<Entity> = q.iter(world).filter(|(_, _, v)| v.get()).map(|(e, _, _)| e).collect();
    let mut groups: HashMap<String, usize> = HashMap::new();
    let mut sorted: HashMap<String, usize> = HashMap::new();
    let std_mats = world.resource::<Assets<StandardMaterial>>();
    let alpha = |e: Entity, w: &World| -> String {
        if let Some(m) = w.get::<MeshMaterial3d<StandardMaterial>>(e) {
            return format!("Std/{:?}", std_mats.get(&m.0).map(|m| m.alpha_mode));
        }
        if let Some(m) = w.get::<MeshMaterial3d<crate::shadowlight::BspMaterial>>(e) {
            let a = w.resource::<Assets<crate::shadowlight::BspMaterial>>().get(&m.0).map(|m| m.base.alpha_mode);
            return format!("Bsp/{a:?}");
        }
        if let Some(m) = w.get::<MeshMaterial3d<crate::gpuanim::AnimMaterial>>(e) {
            let a = w.resource::<Assets<crate::gpuanim::AnimMaterial>>().get(&m.0).map(|m| m.base.alpha_mode);
            return format!("Anim/{a:?}");
        }
        "other".to_string()
    };
    for e in ents {
        let a = alpha(e, world);
        let mut names: Vec<String> = world
            .inspect_entity(e)
            .map(|it| {
                it.filter_map(|(_, c)| {
                    let n = c.name().to_string();
                    (n.starts_with("dxview::") && !n.contains("MeshMaterial3d")).then(|| n.trim_start_matches("dxview::").to_string())
                })
                .collect()
            })
            .unwrap_or_default();
        names.sort();
        let mats: Vec<String> = world
            .inspect_entity(e)
            .map(|it| it.filter_map(|(_, c)| {
                let n = c.name().to_string();
                (n.contains("MeshMaterial3d") && !n.contains("StandardMaterial>") && !n.contains("BspShadow") && !n.contains("VertAnim")).then(|| n.rsplit("::").next().unwrap_or("").to_string())
            }).collect())
            .unwrap_or_default();
        *groups.entry(format!("{a} {} [{}]", mats.join(","), names.join(","))).or_insert(0) += 1;
        // Sorted (see-through) draws by the actor class they belong to: each is a draw of its own.
        if a.contains("Add") || a.contains("Blend") || a.contains("Multiply") || a.contains("Premultiplied") {
            let owner = world.get::<ChildOf>(e).map(|c| c.parent());
            let class = owner
                .and_then(|o| world.get::<crate::actors::MeshActorRef>(o))
                .and_then(|r| {
                    let lvl = &world.resource::<crate::LevelRes>().0;
                    lvl.mesh_actors.get(r.0).and_then(|m| lvl.actors.get(m.actor)).map(|x| x.class.clone())
                })
                .unwrap_or_else(|| {
                    if !names.is_empty() {
                        return names.join(",");
                    }
                    // Nothing of ours on it: the first ancestor with one of our components.
                    let mut up = owner;
                    for _ in 0..6 {
                        let Some(p) = up else { break };
                        let ours: Vec<String> = world
                            .inspect_entity(p)
                            .map(|it| it.filter_map(|(_, c)| c.name().to_string().strip_prefix("dxview::").map(str::to_string)).collect())
                            .unwrap_or_default();
                        if !ours.is_empty() {
                            return format!("under {}", ours.join(","));
                        }
                        up = world.get::<ChildOf>(p).map(|c| c.parent());
                    }
                    "-".to_string()
                });
            *sorted.entry(format!("{a} {class}")).or_insert(0) += 1;
        }
    }
    let mut sv: Vec<_> = sorted.into_iter().collect();
    sv.sort_by(|a, b| b.1.cmp(&a.1));
    for (k, n) in sv.iter().take(25) {
        println!("PROF sorted {n:5}  {k}");
    }
    let mut v: Vec<_> = groups.into_iter().collect();
    v.sort_by(|a, b| b.1.cmp(&a.1));
    for (k, n) in v.iter().take(40) {
        println!("PROF census {n:5}  {k}");
    }
    // UI nodes by the tree they belong to, named by its root's distinctive components (the game's own, else Bevy's
    // short names): what Bevy's UI layout, extract and drawing go through every frame, shown or not. "out" counts
    // the nodes laid out of the flow with Display::None.
    let mut nq = world.query_filtered::<(Entity, Option<&ChildOf>, &InheritedVisibility, &Node), With<Node>>();
    let nodes: Vec<(Entity, Option<Entity>, bool, bool)> =
        nq.iter(world).map(|(e, p, v, n)| (e, p.map(|p| p.parent()), v.get(), n.display == Display::None)).collect();
    let up: HashMap<Entity, Entity> = nodes.iter().filter_map(|&(e, p, _, _)| Some((e, p?))).collect();
    let mut trees: HashMap<Entity, (usize, usize, usize)> = HashMap::new();
    for &(e, _, shown, out) in &nodes {
        let mut root = e;
        while let Some(&p) = up.get(&root) {
            root = p;
        }
        let t = trees.entry(root).or_insert((0, 0, 0));
        *t = (t.0 + 1, t.1 + usize::from(shown), t.2 + usize::from(out));
    }
    const COMMON: &[&str] = &[
        "Node", "ComputedNode", "ComputedUiTargetCamera", "ComputedUiRenderTargetInfo", "UiTransform", "UiGlobalTransform",
        "Visibility", "InheritedVisibility", "ViewVisibility", "ZIndex", "FocusPolicy", "ScrollPosition", "Children",
        "BackgroundColor", "BorderColor", "BorderRadius", "Outline", "Pickable", "Transform", "GlobalTransform",
        "TransformTreeChanged", "ChildOf", "Name", "LayoutConfig", "UiAntiAlias", "IsDefaultUiCamera",
    ];
    let mut named: HashMap<String, (usize, usize, usize, usize)> = HashMap::new();
    for (root, (n, shown, out)) in trees {
        let all: Vec<String> = world.inspect_entity(root).map(|it| it.map(|(_, c)| c.name().to_string()).collect()).unwrap_or_default();
        let ours: Vec<String> = all.iter().filter_map(|c| c.strip_prefix("dxview::").map(str::to_string)).collect();
        let mut names: Vec<String> = if ours.is_empty() {
            all.iter()
                .map(|c| c.split('<').next().unwrap_or(c).rsplit("::").next().unwrap_or(c).to_string())
                .filter(|c| !COMMON.contains(&c.as_str()))
                .collect()
        } else {
            ours
        };
        names.sort();
        names.dedup();
        let k = named.entry(names.join(",")).or_insert((0, 0, 0, 0));
        *k = (k.0 + 1, k.1 + n, k.2 + shown, k.3 + out);
    }
    let mut v: Vec<_> = named.into_iter().collect();
    v.sort_by(|a, b| b.1 .1.cmp(&a.1 .1));
    for (k, (roots, n, shown, out)) in v.iter().take(25) {
        println!("PROF census ui {n:5} nodes ({shown} shown, {out} out) in {roots} tree(s) [{k}]");
    }
    // The meshes and materials modified in the latest frame (each one is re-uploaded, a material's bind group made
    // again), by the tree of the entity drawing them: who rewrites assets every frame.
    let (mesh_ids, mat_ids) = MODIFIED.lock().map(|m| m.clone()).unwrap_or_default();
    let mesh_ids: std::collections::HashSet<bevy::asset::AssetId<Mesh>> = mesh_ids.into_iter().collect();
    let mat_ids: std::collections::HashSet<bevy::asset::AssetId<StandardMaterial>> = mat_ids.into_iter().collect();
    let mut mq = world.query::<(Entity, &Mesh3d, Option<&MeshMaterial3d<StandardMaterial>>, Option<&ChildOf>)>();
    let parts: Vec<(Entity, bool, bool, Option<Entity>)> = mq
        .iter(world)
        .map(|(e, m, mat, p)| (e, mesh_ids.contains(&m.0.id()), mat.is_some_and(|m| mat_ids.contains(&m.0.id())), p.map(|p| p.parent())))
        .filter(|p| p.1 || p.2)
        .collect();
    let mut owners: HashMap<String, (usize, usize)> = HashMap::new();
    for (e, mesh, mat, parent) in parts {
        let mut root = parent.unwrap_or(e);
        while let Some(p) = world.get::<ChildOf>(root) {
            root = p.parent();
        }
        let mut names: Vec<String> = world
            .inspect_entity(root)
            .map(|it| it.filter_map(|(_, c)| c.name().to_string().strip_prefix("dxview::").map(str::to_string)).collect())
            .unwrap_or_default();
        names.sort();
        let k = owners.entry(names.join(",")).or_insert((0, 0));
        *k = (k.0 + usize::from(mesh), k.1 + usize::from(mat));
    }
    let mut v: Vec<_> = owners.into_iter().collect();
    v.sort_by(|a, b| (b.1 .0 + b.1 .1).cmp(&(a.1 .0 + a.1 .1)));
    for (k, (meshes, mats)) in v.iter().take(15) {
        println!("PROF census modified {meshes:4} meshes {mats:3} materials [{k}]");
    }
}

/// The mesh and material assets modified in the latest frame (scene_stats_system), for the census.
#[allow(clippy::type_complexity)]
static MODIFIED: Mutex<(Vec<bevy::asset::AssetId<bevy::prelude::Mesh>>, Vec<bevy::asset::AssetId<bevy::prelude::StandardMaterial>>)> =
    Mutex::new((Vec::new(), Vec::new()));

/// With DXVIEW_PROF: which kinds of entity have their GlobalTransform changed each frame (what Bevy's transform
/// propagation, visibility and render extraction redo), grouped by archetype and named by its dxview components.
#[allow(clippy::too_many_arguments)]
/// Names for the census without Bevy's debug feature (component names are hidden then): by TypeId.
fn known_name(t: std::any::TypeId) -> Option<&'static str> {
    use std::any::TypeId as T;
    macro_rules! k {
        ($($ty:ty => $n:expr),* $(,)?) => {{
            $(if t == T::of::<$ty>() { return Some($n); })*
            None
        }};
    }
    k!(
        bevy::prelude::Name => "Name",
        bevy::prelude::Mesh3d => "Mesh3d",
        bevy::mesh::skinning::SkinnedMesh => "SkinnedMesh",
        bevy::prelude::MeshMaterial3d<bevy::prelude::StandardMaterial> => "Mat<Std>",
        bevy::prelude::MeshMaterial3d<crate::skeletal::ActorMaterial> => "Mat<Actor>",
        bevy::prelude::Camera => "Camera",
        bevy::prelude::PointLight => "PointLight",
        bevy::prelude::SpotLight => "SpotLight",
        bevy::prelude::DirectionalLight => "DirectionalLight",
        bevy::prelude::Node => "Node",
        bevy::camera::visibility::RenderLayers => "RenderLayers",
        bevy::camera::primitives::Aabb => "Aabb",
        bevy::light::NotShadowCaster => "NotShadowCaster",
        crate::skeletal::SkelBody => "SkelBody",
        crate::ai::Npc => "Npc",
        crate::ai::HeldModel => "HeldModel",
        crate::ai::HeldRoot => "HeldRoot",
        crate::actors::EnvMapped => "EnvMapped",
        crate::weapons::MuzzleFlashPart => "MuzzleFlashPart",
        crate::FlyCam => "FlyCam",
    )
}

pub fn transform_census_system(
    moved: bevy::prelude::Query<bevy::prelude::Entity, bevy::prelude::Changed<bevy::prelude::GlobalTransform>>,
    vis: bevy::prelude::Query<bevy::prelude::Entity, bevy::prelude::Changed<bevy::prelude::ViewVisibility>>,
    mats: bevy::prelude::Query<bevy::prelude::Entity, bevy::prelude::Changed<bevy::prelude::MeshMaterial3d<bevy::prelude::StandardMaterial>>>,
    shown: bevy::prelude::Query<bevy::prelude::Entity, bevy::prelude::Changed<bevy::prelude::Visibility>>,
    entities: &bevy::ecs::entity::Entities,
    archetypes: &bevy::ecs::archetype::Archetypes,
    components: &bevy::ecs::component::Components,
    mut acc: bevy::prelude::Local<HashMap<(u8, bevy::ecs::archetype::ArchetypeId), u64>>,
    mut frames: bevy::prelude::Local<u32>,
) {
    if !ON.load(Ordering::Relaxed) {
        return;
    }
    for (kind, it) in [
        (0u8, moved.iter().collect::<Vec<_>>()),
        (1, vis.iter().collect()),
        (2, mats.iter().collect()),
        (3, shown.iter().collect()),
    ] {
        for e in it {
            if let Ok(Some(loc)) = entities.get(e) {
                *acc.entry((kind, loc.archetype_id)).or_insert(0) += 1;
            }
        }
    }
    *frames += 1;
    // After the first 60 frames, then every 300.
    if *frames != 60 && *frames % 300 != 0 {
        return;
    }
    let n = if *frames == 60 { 60.0 } else if *frames == 300 { 240.0 } else { 300.0 };
    let mut v: Vec<_> = acc.drain().collect();
    v.sort_by(|a, b| b.1.cmp(&a.1));
    let mut tot = [0u64; 4];
    for ((k, _), c) in &v {
        tot[*k as usize] += c;
    }
    println!(
        "PROF changed per frame: {:.0} GlobalTransforms, {:.0} ViewVisibility, {:.0} StandardMaterial handles",
        tot[0] as f64 / n,
        tot[1] as f64 / n,
        tot[2] as f64 / n
    );
    for ((k, a), c) in v.iter().take(30) {
        let Some(arch) = archetypes.get(*a) else { continue };
        let mut names: Vec<String> = arch
            .components()
            .iter()
            .filter_map(|id| components.get_info(*id))
            .map(|i| match i.type_id().and_then(known_name) {
                // Without Bevy's debug feature names are hidden: ours and Bevy's usual ones by type.
                Some(n) => n.to_string(),
                None => i.name().to_string(),
            })
            .map(|s| {
                // Short names: the last path segment (inside a generic: its argument's).
                let base = s.split('<').next().unwrap_or(&s).rsplit("::").next().unwrap_or("").to_string();
                match s.split_once('<') {
                    Some((_, arg)) => format!("{base}<{}>", arg.trim_end_matches('>').rsplit("::").next().unwrap_or("")),
                    None => base,
                }
            })
            .filter(|s| {
                !matches!(
                    s.as_str(),
                    "Transform" | "GlobalTransform" | "TransformTreeChanged" | "InheritedVisibility" | "ViewVisibility" | "Visibility" | "ChildOf" | "Children"
                )
            })
            .collect();
        names.sort();
        names.dedup();
        let kind = ["xform", "vis", "mat", "shown"][*k as usize];
        println!("PROF changed {kind} {:7.1}/frame  [{}] ({} comps)", *c as f64 / n, names.join(","), arch.component_count());
    }
}

/// With DXVIEW_PROF or DXVIEW_SCHEDLOG set: once, a few seconds in, how each main schedule is built - its systems,
/// the `apply_deferred` sync points Bevy put between systems with Commands and those ordered after them (every one
/// is a barrier: all workers wait, then the commands are applied one by one).
/// With Bevy's debug names (the spans build) it also lists the systems that hold commands before each sync point.
pub fn schedule_report_system(world: &mut bevy::prelude::World, mut done: bevy::prelude::Local<u32>) {
    use bevy::prelude::*;
    if *done > 300 || !(self::on() || env_on!("DXVIEW_SCHEDLOG")) {
        return;
    }
    *done += 1;
    if *done != 300 {
        return;
    }
    let deferred_ty = std::any::TypeId::of::<bevy::ecs::schedule::ApplyDeferred>();
    let schedules = world.resource::<Schedules>();
    let labels: [(&str, bevy::ecs::intern::Interned<dyn bevy::ecs::schedule::ScheduleLabel>); 4] = [
        ("First", First.intern()),
        ("PreUpdate", PreUpdate.intern()),
        ("Update", Update.intern()),
        ("PostUpdate", PostUpdate.intern()),
    ];
    let names = env_on!("DXVIEW_SCHEDLOG");
    for (name, label) in labels {
        let Some(s) = schedules.get(label) else { continue };
        let Ok(systems) = s.systems() else { continue };
        let (mut n, mut syncs, mut deferred) = (0, 0, 0);
        let mut pending: Vec<String> = Vec::new();
        for (_, sys) in systems {
            n += 1;
            if sys.system_type() == deferred_ty {
                syncs += 1;
                if names {
                    println!("PROF sched {name} sync {syncs} after: {}", pending.join(", "));
                }
                pending.clear();
                continue;
            }
            if sys.has_deferred() {
                deferred += 1;
                if names {
                    pending.push(sys.name().to_string());
                }
            }
        }
        println!("PROF sched {name}: {n} systems, {syncs} sync points, {deferred} with commands");
    }
}

/// With DXVIEW_PROF: how many of these components change a frame (written, or added). Each one costs work later in
/// the frame: a changed UI Node runs Bevy's UI layout again, a changed light or Visibility is extracted again.
#[allow(clippy::type_complexity)]
pub fn change_census_system(
    nodes: bevy::prelude::Query<(), bevy::prelude::Changed<bevy::prelude::Node>>,
    vis: bevy::prelude::Query<(), bevy::prelude::Changed<bevy::prelude::Visibility>>,
    points: bevy::prelude::Query<(), bevy::prelude::Changed<bevy::prelude::PointLight>>,
    spots: bevy::prelude::Query<(), bevy::prelude::Changed<bevy::prelude::SpotLight>>,
    images: bevy::prelude::Query<(), bevy::prelude::Changed<bevy::prelude::ImageNode>>,
    texts: bevy::prelude::Query<(), bevy::prelude::Changed<bevy::prelude::Text>>,
    xforms: bevy::prelude::Query<(), bevy::prelude::Changed<bevy::prelude::Transform>>,
    mut acc: bevy::prelude::Local<([u64; 7], u32)>,
) {
    if !ON.load(Ordering::Relaxed) {
        return;
    }
    let (sum, frames) = &mut *acc;
    for (i, n) in [
        nodes.iter().count(),
        vis.iter().count(),
        points.iter().count(),
        spots.iter().count(),
        images.iter().count(),
        texts.iter().count(),
        xforms.iter().count(),
    ]
    .into_iter()
    .enumerate()
    {
        sum[i] += n as u64;
    }
    *frames += 1;
    if *frames < 300 {
        return;
    }
    let f = *frames as f64;
    println!(
        "PROF changed components per frame: {:.1} Node, {:.1} Visibility, {:.1} PointLight, {:.1} SpotLight, {:.1} ImageNode, {:.1} Text, {:.1} Transform",
        sum[0] as f64 / f,
        sum[1] as f64 / f,
        sum[2] as f64 / f,
        sum[3] as f64 / f,
        sum[4] as f64 / f,
        sum[5] as f64 / f,
        sum[6] as f64 / f
    );
    *acc = ([0; 7], 0);
}

/// A mesh's vertices; 0 for one only the graphics card has (counting those panics).
fn verts(m: &bevy::mesh::Mesh) -> usize {
    if m.try_attribute(bevy::mesh::Mesh::ATTRIBUTE_POSITION).is_ok() { m.count_vertices() } else { 0 }
}
