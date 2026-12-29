//! Saves are written by a thread of their own: a save late in a mission is a megabyte or more of text, and writing it
//! out (and any virus scanner looking at it) held the picture still at every autosave. The game's state is copied in the
//! frame that saves; everything after that happens here, one job after another.
//!
//! [`flush`] waits for what's under way. Whatever reads saves calls it first, and so does leaving the game.

use std::sync::mpsc::Sender;
use std::sync::{Condvar, Mutex};

type Job = Box<dyn FnOnce() + Send>;

static QUEUE: Mutex<Option<Sender<Job>>> = Mutex::new(None);
static WAITING: Mutex<usize> = Mutex::new(0);
static DONE: Condvar = Condvar::new();

/// Counts its job as done however it ends.
struct Finished;

impl Drop for Finished {
    fn drop(&mut self) {
        let mut n = WAITING.lock().unwrap_or_else(|e| e.into_inner());
        *n = n.saturating_sub(1);
        DONE.notify_all();
    }
}

/// Does `job` on the save thread (here and now if there can't be one).
pub fn run(job: impl FnOnce() + Send + 'static) {
    *WAITING.lock().unwrap_or_else(|e| e.into_inner()) += 1;
    let job: Job = Box::new(move || {
        let _done = Finished;
        job();
    });
    let mut q = QUEUE.lock().unwrap_or_else(|e| e.into_inner());
    if q.is_none() {
        let (tx, rx) = std::sync::mpsc::channel::<Job>();
        let spawned = std::thread::Builder::new().name("saves".into()).spawn(move || {
            while let Ok(job) = rx.recv() {
                // (One that fails mustn't take the later ones with it.)
                let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(job));
            }
        });
        if spawned.is_ok() {
            *q = Some(tx);
        }
    }
    let left = match q.as_ref() {
        Some(tx) => tx.send(job).err().map(|e| e.0),
        None => Some(job),
    };
    drop(q);
    if let Some(job) = left {
        job();
    }
}

/// Waits until every save asked for is on the disk.
pub fn flush() {
    let mut n = WAITING.lock().unwrap_or_else(|e| e.into_inner());
    while *n > 0 {
        n = DONE.wait(n).unwrap_or_else(|e| e.into_inner());
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::sync::Arc;

    #[test]
    fn jobs_run_in_order_and_one_failing_stops_nothing() {
        let n = Arc::new(AtomicU32::new(0));
        let (a, b) = (n.clone(), n.clone());
        super::run(move || {
            std::thread::sleep(std::time::Duration::from_millis(30));
            a.store(1, Ordering::SeqCst);
        });
        super::run(|| std::panic::resume_unwind(Box::new("on purpose")));
        super::run(move || {
            let _ = b.compare_exchange(1, 2, Ordering::SeqCst, Ordering::SeqCst);
        });
        super::flush();
        assert_eq!(n.load(Ordering::SeqCst), 2);
    }
}
