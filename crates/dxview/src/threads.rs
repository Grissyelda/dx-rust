//! Worker threads. Bevy hands every small loop (visibility, transforms, change checks) to its compute pool, and wakes
//! the pool's threads for each: made for tens of thousands of entities. A map of ours has several hundred, and waking
//! a thread takes longer than most of those loops do. Measured without a GPU's share, Liberty Island: 129 wake-ups
//! and 5.9 ms a frame with two workers, 36 and 5.5 ms with one (with which Bevy runs those loops in place). So
//! Bevy's compute pool has a single thread, and the work worth sharing out (posing people, finishing command
//! buffers) goes to our own pool (`for_each`), asleep the rest of the time: one thread per two hardware threads (about
//! one per physical core), 2 to 8. IO gets 1 thread (the game loads levels and decodes sounds on its own threads)
//! and async compute 2-4 (Bevy compiles pipelines there).
//!
//! Settings > Enhancements > Display: CPU Worker Threads (WorkerThreads, an index into STEPS; 0 = Auto) or env
//! DXVIEW_THREADS=n sets our pool's size; DXVIEW_BEVY_THREADS=n Bevy's.

use std::sync::{Mutex, OnceLock};

use bevy::tasks::{TaskPool, TaskPoolBuilder};
use bevy::app::{TaskPoolOptions, TaskPoolPlugin, TaskPoolThreadAssignmentPolicy};

/// The menu's choices (0 = Auto).
pub const STEPS: [usize; 7] = [0, 2, 4, 6, 8, 12, 16];

/// The menu index for a WorkerThreads setting.
pub fn step_index(v: f32) -> f32 {
    v.round().clamp(0.0, (STEPS.len() - 1) as f32)
}

/// Hardware threads the OS reports.
pub fn hardware() -> usize {
    std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4)
}

/// Compute threads for `hw` hardware threads and a requested count (0 = auto).
pub fn compute_threads(hw: usize, requested: usize) -> usize {
    if requested > 0 {
        return requested.clamp(1, hw.max(1) * 2);
    }
    (hw / 2).clamp(2, 8)
}

static POOL: OnceLock<TaskPool> = OnceLock::new();

/// Our own workers, for the few loops worth sharing out.
fn pool() -> &'static TaskPool {
    POOL.get_or_init(|| {
        let n = compute_threads(hardware(), requested());
        TaskPoolBuilder::new().num_threads(n).thread_name("Worker".into()).build()
    })
}

/// `f` for every item, shared out over our workers and this thread (each takes the next one when it's done).
pub fn for_each<T: Send>(items: Vec<T>, f: impl Fn(T) + Sync) {
    if items.len() < 2 {
        items.into_iter().for_each(f);
        return;
    }
    let tasks = items.len().min(pool().thread_num());
    let next = Mutex::new(items.into_iter());
    let (next, f) = (&next, &f);
    pool().scope(|s| {
        for _ in 0..tasks {
            s.spawn(async move {
                loop {
                    let Some(item) = next.lock().ok().and_then(|mut n| n.next()) else { break };
                    f(item);
                }
            });
        }
    });
}

/// The worker count asked for (0 = auto).
fn requested() -> usize {
    std::env::var("DXVIEW_THREADS")
        .ok()
        .and_then(|v| v.trim().parse::<usize>().ok())
        .unwrap_or_else(|| STEPS[step_index(setting!("WorkerThreads")) as usize])
}

/// Async compute threads (pipeline compiles, fire texture batches): a quarter of the hardware threads, 2 to 4.
pub fn async_threads(hw: usize) -> usize {
    (hw / 4).clamp(2, 4)
}

fn policy(n: usize) -> TaskPoolThreadAssignmentPolicy {
    TaskPoolThreadAssignmentPolicy {
        min_threads: n,
        max_threads: n,
        percent: 1.0,
        on_thread_spawn: None,
        on_thread_destroy: None,
    }
}

pub fn task_pools() -> TaskPoolPlugin {
    let hw = hardware();
    let compute = std::env::var("DXVIEW_BEVY_THREADS").ok().and_then(|v| v.trim().parse::<usize>().ok()).unwrap_or(1).max(1);
    // Async compute: Bevy compiles every render pipeline there (PipelineCache -> AsyncComputeTaskPool). With one
    // thread a switch to Modern (~80 new pipelines: prepasses, water, glass, shadows) compiled them one after
    // another for seconds while the frozen frame / loading screen waited. These threads sleep the rest of the time.
    let async_n = async_threads(hw);
    println!("dxview: {hw} hardware threads, {} worker threads ({compute} for the engine), {async_n} pipeline compile threads", pool().thread_num());
    TaskPoolPlugin {
        task_pool_options: TaskPoolOptions {
            min_total_threads: compute + 1 + async_n,
            max_total_threads: compute + 1 + async_n,
            io: TaskPoolThreadAssignmentPolicy { percent: 0.0, ..policy(1) },
            async_compute: TaskPoolThreadAssignmentPolicy { percent: 0.0, ..policy(async_n) },
            compute: policy(compute),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes() {
        assert_eq!(compute_threads(4, 0), 2);
        assert_eq!(compute_threads(8, 0), 4); // Steam Deck
        assert_eq!(compute_threads(12, 0), 6); // Ryzen 5 3600
        assert_eq!(compute_threads(28, 0), 8); // Xeon E5-2680 v4
        assert_eq!(compute_threads(56, 0), 8); // two of them
        assert_eq!(compute_threads(28, 6), 6);
    }
}

/// The render thread's per-camera schedules (Core3d / Core2d: prepass, opaque, transparent, post passes) run on the
/// render thread itself instead of being handed out to the worker pool. Their systems are tiny and ordered (each
/// records its pass's commands) and the pool gained nothing from them; worse, a main-world system waiting on its
/// own parallel loop (Bevy's calculate_bounds) kept picking up those render tasks while it waited and couldn't
/// return until the render thread finished its cameras - 3.5 ms of the main thread's PostUpdate on a Ryzen 3600.
pub struct RenderSchedulesPlugin;

impl bevy::app::Plugin for RenderSchedulesPlugin {
    fn build(&self, app: &mut bevy::app::App) {
        if env_on!("DXVIEW_MT_RENDER_GRAPH") {
            return;
        }
        let Some(render) = app.get_sub_app_mut(bevy::render::RenderApp) else { return };
        render.edit_schedule(bevy::core_pipeline::Core3d, |s| {
            s.set_executor(bevy::ecs::schedule::SingleThreadedExecutor::new());
        });
        render.edit_schedule(bevy::core_pipeline::Core2d, |s| {
            s.set_executor(bevy::ecs::schedule::SingleThreadedExecutor::new());
        });
        // ... and so does the graph that holds them; its passes then record into one shared command encoder.
        render.edit_schedule(bevy::render::renderer::RenderGraph, |s| {
            s.set_executor(bevy::ecs::schedule::SingleThreadedExecutor::new());
        });
        bevy::render::renderer::share_encoders(!env_on!("DXVIEW_OWN_ENCODERS"));
        bevy::render::renderer::finish_encoders_on(pool());
        // Copying what changed to the render world is the one moment both threads wait for each other: a hundred tiny
        // systems, run in order for the same reason as above. DXVIEW_MT_EXTRACT=1 = Bevy's way.
        if !cfg!(target_os = "macos") && !env_on!("DXVIEW_MT_EXTRACT") {
            render.edit_schedule(bevy::render::ExtractSchedule, |s| {
                s.set_executor(bevy::ecs::schedule::SingleThreadedExecutor::new());
            });
        }
        // The render world's own Render schedule (prepare, queue, sort) runs in order on the render thread too,
        // instead of handing each system to the worker pool the main world is busy with (their own parallel loops
        // still use it). Measured on a Ryzen 5 3600, Modern: 17.5 -> 16.0 ms a frame. DXVIEW_MT_RENDER=1 = Bevy's
        // multi-threaded executor. Not on macOS: Metal surface setup there must run on the main thread, which only
        // Bevy's own executor arranges for this schedule (the single-threaded one aborted at start, GitHub #76).
        if !cfg!(target_os = "macos") && !env_on!("DXVIEW_MT_RENDER") {
            render.edit_schedule(bevy::render::Render, |s| {
                s.set_executor(bevy::ecs::schedule::SingleThreadedExecutor::new());
            });
        }
    }
}

/// Which main-world schedules run their systems in order on the main thread instead of handing each one to the
/// worker pool. Our Update holds about 160 systems, most doing 2-10 µs of work: handed out one by one the
/// scheduler's own overhead (waking threads, waiting on each) was twice the work. Run in order they cost what they
/// do, and the heavy ones (Bevy's transform and visibility passes, our parallel loops) still spread their loops over
/// the workers. Env DXVIEW_ST_SCHEDULES="Update,PostUpdate" (or "none") overrides the default for measurements.
pub struct ExecutorPlugin;

/// The default set (see ExecutorPlugin).
const ST_DEFAULT: &str = "First,PreUpdate,Fixed,Update,PostUpdate,Last";

impl bevy::app::Plugin for ExecutorPlugin {
    fn build(&self, app: &mut bevy::app::App) {
        use bevy::app::{First, Last, PostUpdate, PreUpdate, Update};
        use bevy::ecs::schedule::SingleThreadedExecutor;
        let list = std::env::var("DXVIEW_ST_SCHEDULES").unwrap_or_else(|_| ST_DEFAULT.to_string());
        for name in list.split(',').map(|s| s.trim()) {
            match name {
                "First" => app.edit_schedule(First, |s| { s.set_executor(SingleThreadedExecutor::new()); }),
                "PreUpdate" => app.edit_schedule(PreUpdate, |s| { s.set_executor(SingleThreadedExecutor::new()); }),
                "Update" => app.edit_schedule(Update, |s| { s.set_executor(SingleThreadedExecutor::new()); }),
                "PostUpdate" => app.edit_schedule(PostUpdate, |s| { s.set_executor(SingleThreadedExecutor::new()); }),
                "Fixed" => app.edit_schedule(bevy::app::RunFixedMainLoop, |s| { s.set_executor(SingleThreadedExecutor::new()); }),
                "Last" => app.edit_schedule(Last, |s| { s.set_executor(SingleThreadedExecutor::new()); }),
                _ => continue,
            };
            if std::env::var_os("DXVIEW_ST_SCHEDULES").is_some() {
                println!("dxview: schedule {name} runs single-threaded");
            }
        }
        // Measurement switch: Update without Bevy's automatic apply_deferred sync points (commands then apply once,
        // at the end of the schedule).
        if env_on!("DXVIEW_NO_AUTO_SYNC") {
            app.edit_schedule(Update, |s| {
                let mut b = s.get_build_settings();
                b.auto_insert_apply_deferred = false;
                s.set_build_settings(b);
            });
            println!("dxview: Update without automatic sync points");
        }
    }
}
