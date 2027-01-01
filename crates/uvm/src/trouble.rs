//! What went wrong or was left undone while scripts ran, from every `Vm` of the program together: for a report a person can
//! read (the game writes it). Each thing is noted once, with how often and who asked.

use crate::name::Nm;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Kind {
    /// A function the game can't do yet.
    Unmet,
    /// A script that ran on, or called itself, without end: stopped.
    Stopped,
    /// Something was asked of an object that isn't there.
    Nothing,
    /// A variable of an object the game doesn't keep: its starting value was given. (Only when looking closely.)
    Assumed,
    /// Something a script set on an object in the world that the game didn't take over. (Only when looking closely.)
    Kept,
}

/// Seen where, by whom, how often.
#[derive(Clone, Debug)]
pub struct Seen {
    pub kind: Kind,
    /// Whose, and its name.
    pub class: Nm,
    pub name: Nm,
    /// The function that asked.
    pub by: (Nm, Nm),
    pub map: Nm,
    pub times: u32,
    /// In words, where there is more to say.
    pub more: String,
}

type Key = (Kind, Nm, Nm, (Nm, Nm));

static ALL: Mutex<Option<(HashMap<Key, Seen>, Nm, u64)>> = Mutex::new(None);
static CLOSE: AtomicBool = AtomicBool::new(false);

/// More than this many different things is a mod in real trouble: the rest aren't kept.
const MOST: usize = 4000;

fn all() -> MutexGuard<'static, Option<(HashMap<Key, Seen>, Nm, u64)>> {
    ALL.lock().unwrap_or_else(|e| e.into_inner())
}

/// Also note the variables that were assumed (many, and most of them rightly).
pub fn look_closely(on: bool) {
    CLOSE.store(on, Ordering::Relaxed);
}

pub fn closely() -> bool {
    CLOSE.load(Ordering::Relaxed)
}

/// Where the game is now.
pub fn at(map: &str) {
    all().get_or_insert_with(|| (HashMap::new(), Nm::NONE, 0)).1 = Nm::new(map);
}

pub fn note(kind: Kind, class: Nm, name: Nm, by: (Nm, Nm), more: impl FnOnce() -> String) {
    let mut a = all();
    let (seen, map, changes) = a.get_or_insert_with(|| (HashMap::new(), Nm::NONE, 0));
    let full = seen.len() >= MOST;
    match seen.get_mut(&(kind, class, name, by)) {
        Some(s) => s.times = s.times.saturating_add(1),
        None if full => {}
        None => {
            *changes += 1;
            let map = *map;
            seen.insert((kind, class, name, by), Seen { kind, class, name, by, map, times: 1, more: more() });
        }
    }
}

/// How many different things went wrong so far (what was only noted for a closer look aside).
pub fn faults() -> u64 {
    list().iter().filter(|s| matches!(s.kind, Kind::Unmet | Kind::Stopped | Kind::Nothing)).count() as u64
}

/// Counts up whenever something new was noted.
pub fn changes() -> u64 {
    all().as_ref().map_or(0, |a| a.2)
}

/// All of it, the most frequent of each kind first.
pub fn list() -> Vec<Seen> {
    let mut v: Vec<Seen> = all().as_ref().map(|a| a.0.values().cloned().collect()).unwrap_or_default();
    v.sort_by(|a, b| (a.kind, b.times, a.class.as_str(), a.name.as_str()).cmp(&(b.kind, a.times, b.class.as_str(), b.name.as_str())));
    v
}

/// A mark on a function that it has run.
#[derive(Debug, Default)]
pub struct Ran(AtomicBool);

impl Ran {
    pub fn mark(&self) {
        if !self.yes() {
            self.0.store(true, Ordering::Relaxed);
        }
    }

    pub fn yes(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

impl Clone for Ran {
    fn clone(&self) -> Ran {
        Ran(AtomicBool::new(self.yes()))
    }
}
