//! Ending a search early, from another thread.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

/// Tells the searches it was given to that their answer is no longer wanted.
#[derive(Default)]
pub struct Stop(Mutex<Flags>);

#[derive(Default)]
struct Flags {
    is_set: bool,
    searches: Vec<Arc<AtomicBool>>,
}

impl Stop {
    pub fn now(&self) {
        let mut flags = self.0.lock().unwrap();
        flags.is_set = true;
        flags.searches.iter().for_each(|done| done.store(true, Ordering::Relaxed));
    }

    pub fn is_set(&self) -> bool {
        self.0.lock().unwrap().is_set
    }

    /// The flag by which one search knows that it is done. It is set by the
    /// search itself when it has an answer, or by `now`.
    pub(super) fn flag(&self) -> Arc<AtomicBool> {
        let mut flags = self.0.lock().unwrap();
        let done = Arc::new(AtomicBool::new(flags.is_set));
        flags.searches.push(done.clone());
        done
    }
}
