//! Looks at something of Windows again and again, beside the rest of the
//! program, for as long as somebody wants to know it.

use crate::app::MSG_FRESH;
use crate::desk::*;
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

pub struct Watch<T> {
    state: Mutex<State<T>>,
    bell: Condvar,
}

struct State<T> {
    now: Option<T>,
    wanted: Option<Instant>,
    busy: bool,
    hurry: bool,
}

impl<T: Clone + Default + PartialEq + Send + 'static> Watch<T> {
    pub const fn new() -> Watch<T> {
        Watch { state: Mutex::new(State { now: None, wanted: None, busy: false, hurry: false }), bell: Condvar::new() }
    }

    /// Gives what was found last. It never waits.
    pub fn get(&'static self, every: u64, look: fn() -> T) -> T {
        let mut state = lock(&self.state);
        state.wanted = Some(Instant::now());
        if !state.busy && !pretending() {
            state.busy = true;
            with_objects(move || self.go_on(Duration::from_millis(every), look));
        }
        state.now.clone().unwrap_or_default()
    }

    fn go_on(&self, every: Duration, look: fn() -> T) {
        loop {
            let now = Some(look());
            let mut state = lock(&self.state);
            let changed = state.now != now;
            state.now = now;
            state.busy = state.wanted.is_some_and(|at| at.elapsed() < Duration::from_secs(15));
            if changed {
                post(MSG_FRESH, 0, 0);
            }
            if !state.busy {
                return;
            }
            let end = Instant::now() + every;
            while !state.hurry {
                let rest = end.saturating_duration_since(Instant::now());
                if rest.is_zero() {
                    break;
                }
                state = self.bell.wait_timeout(state, rest).unwrap_or_else(|broken| broken.into_inner()).0;
            }
            state.hurry = false;
        }
    }

    /// Looks now, because something was just changed.
    pub fn again(&self) {
        lock(&self.state).hurry = true;
        self.bell.notify_all();
    }
}
