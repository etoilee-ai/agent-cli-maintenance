//! Admission and confirmed completion of owned background work.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError, Weak};
use std::time::Instant;

/// Why work was refused or its exit could not be confirmed.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, thiserror::Error, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum ShutdownError {
    /// The gate is closed and admits no new work.
    #[error("the shutdown gate is closed and takes no new work")]
    Stopping,
    /// The owner could not confirm that all admitted work exited.
    #[error("WORK_EXIT_UNCONFIRMED: could not confirm that owned work exited")]
    Unconfirmed,
}

#[derive(Default)]
struct State {
    closing: bool,
    pending: usize,
    failed: bool,
    listeners: BTreeMap<u64, Box<dyn FnOnce() + Send>>,
    next_listener: u64,
}

#[derive(Default)]
pub struct Shutdown {
    state: Mutex<State>,
    changed: Condvar,
}

/// A read-only snapshot. Pending work is not evidence of a cleanup failure.
/// `unconfirmed` is sticky after work is dropped without confirmation, including panic.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShutdownStatus {
    pub closing: bool,
    pub pending: usize,
    pub unconfirmed: bool,
}

impl ShutdownStatus {
    pub fn check_admission(self) -> Result<(), ShutdownError> {
        if self.unconfirmed {
            Err(ShutdownError::Unconfirmed)
        } else if self.closing {
            Err(ShutdownError::Stopping)
        } else {
            Ok(())
        }
    }
}

impl State {
    fn status(&self) -> ShutdownStatus {
        ShutdownStatus {
            closing: self.closing,
            pending: self.pending,
            unconfirmed: self.failed,
        }
    }
}

impl Shutdown {
    pub fn status(&self) -> ShutdownStatus {
        self.state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .status()
    }

    /// Check without registering work. `admit` performs the same check atomically.
    pub fn check_admission(&self) -> Result<(), ShutdownError> {
        self.status().check_admission()
    }

    pub fn admit(self: &Arc<Self>) -> Result<Work, ShutdownError> {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        state.status().check_admission()?;
        state.pending += 1;
        Ok(Work {
            shutdown: self.clone(),
            confirmed: false,
            completion: None,
        })
    }

    /// Close admission, then notify listeners outside the state lock.
    /// Listeners must return promptly. All listeners are notified even if one panics.
    pub fn close(&self) {
        let listeners = {
            let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
            state.closing = true;
            std::mem::take(&mut state.listeners)
        };
        let mut panic = None;
        for listener in listeners.into_values() {
            if let Err(error) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(listener)) {
                panic.get_or_insert(error);
            }
        }
        if let Some(error) = panic {
            std::panic::resume_unwind(error);
        }
    }

    /// Observe closure without taking ownership of this gate. An already closed gate
    /// invokes the listener immediately. Dropping the registration removes a pending
    /// listener; a listener already taken by concurrent `close` may still run.
    pub fn on_close(
        self: &Arc<Self>,
        listener: impl FnOnce() + Send + 'static,
    ) -> CloseRegistration {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        if state.closing {
            drop(state);
            listener();
            return CloseRegistration {
                shutdown: Weak::new(),
                id: 0,
            };
        }
        let id = state.next_listener;
        state.next_listener = id.checked_add(1).expect("too many shutdown listeners");
        state.listeners.insert(id, Box::new(listener));
        CloseRegistration {
            shutdown: Arc::downgrade(self),
            id,
        }
    }

    pub fn is_closing(&self) -> bool {
        self.state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .closing
    }

    /// A timeout is not completion: retrying continues to wait for the same workers.
    pub fn wait(&self, deadline: Instant) -> Result<(), ShutdownError> {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        while state.pending > 0 {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(ShutdownError::Unconfirmed);
            }
            state = self
                .changed
                .wait_timeout(state, remaining)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
        if state.failed {
            Err(ShutdownError::Unconfirmed)
        } else {
            Ok(())
        }
    }
}

/// Keeps a close listener registered; does not keep its gate alive.
#[must_use = "keep this registration while closure must be observed"]
pub struct CloseRegistration {
    shutdown: Weak<Shutdown>,
    id: u64,
}
impl Drop for CloseRegistration {
    fn drop(&mut self) {
        if let Some(shutdown) = self.shutdown.upgrade() {
            // Drop captured values outside the lock: they may own other registrations.
            let listener = shutdown
                .state
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .listeners
                .remove(&self.id);
            drop(listener);
        }
    }
}

/// Dropping on panic must never certify that a process exited.
pub struct Work {
    shutdown: Arc<Shutdown>,
    confirmed: bool,
    completion: Option<Completion>,
}

/// Read-only evidence that the owner confirmed completion, even after its work handle is gone.
#[derive(Clone)]
pub struct Completion(Arc<AtomicBool>);

impl Completion {
    pub fn is_confirmed(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }
}

impl Work {
    pub fn completion(&mut self) -> Completion {
        self.completion
            .get_or_insert_with(|| Completion(Arc::new(AtomicBool::new(false))))
            .clone()
    }

    pub fn confirm(mut self) {
        self.confirmed = true;
        if let Some(completion) = &self.completion {
            completion.0.store(true, Ordering::Release);
        }
    }
}

impl Drop for Work {
    fn drop(&mut self) {
        let mut state = self
            .shutdown
            .state
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        state.pending -= 1;
        state.failed |= !self.confirmed;
        self.shutdown.changed.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waiting_timeout_is_recoverable_but_abandoned_work_blocks_admission() {
        let gate = Arc::new(Shutdown::default());
        let work = gate.admit().unwrap();
        assert_eq!(gate.wait(Instant::now()), Err(ShutdownError::Unconfirmed));
        assert!(!gate.status().unconfirmed);
        assert_eq!(gate.status().pending, 1);
        gate.check_admission().unwrap();
        work.confirm();
        gate.wait(Instant::now()).unwrap();
        drop(gate.admit().unwrap());
        assert!(gate.status().unconfirmed);
        assert_eq!(gate.status().pending, 0);
        assert!(matches!(gate.admit(), Err(ShutdownError::Unconfirmed)));
        gate.close();
        assert_eq!(gate.check_admission(), Err(ShutdownError::Unconfirmed));
    }

    #[test]
    fn close_listeners_are_removable_reentrant_and_work_after_closure() {
        let gate = Arc::new(Shutdown::default());
        let count = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let observed = count.clone();
        let removed = gate.on_close(move || {
            observed.fetch_add(100, Ordering::SeqCst);
        });
        drop(removed);
        let observed = count.clone();
        let nested = gate.clone();
        let _live = gate.on_close(move || {
            assert!(nested.is_closing());
            let _immediate = nested.on_close(move || {
                observed.fetch_add(1, Ordering::SeqCst);
            });
        });
        gate.close();
        gate.close();
        assert_eq!(count.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn a_panicking_listener_does_not_skip_other_listeners() {
        let gate = Arc::new(Shutdown::default());
        let _first = gate.on_close(|| panic!("fixture callback"));
        let observed = Arc::new(AtomicBool::new(false));
        let flag = observed.clone();
        let _second = gate.on_close(move || {
            flag.store(true, Ordering::SeqCst);
        });
        assert!(std::panic::catch_unwind(|| gate.close()).is_err());
        assert!(observed.load(Ordering::SeqCst));
        assert!(gate.is_closing());
    }

    #[test]
    fn completion_requires_confirmation_and_survives_the_work_handle() {
        let shutdown = Arc::new(Shutdown::default());
        let mut work = shutdown.admit().unwrap();
        let completion = work.completion();
        assert!(!completion.is_confirmed());
        work.confirm();
        assert!(completion.is_confirmed());
        let mut unconfirmed = shutdown.admit().unwrap();
        let pending = unconfirmed.completion();
        drop(unconfirmed);
        assert!(!pending.is_confirmed());
    }

    #[test]
    fn closing_refuses_work_and_timeout_does_not_count_as_exit() {
        let shutdown = Arc::new(Shutdown::default());
        let work = shutdown.admit().unwrap();
        shutdown.close();
        assert!(shutdown.admit().is_err());
        assert_eq!(
            shutdown.wait(Instant::now()),
            Err(ShutdownError::Unconfirmed)
        );
        work.confirm();
        assert!(shutdown.wait(Instant::now()).is_ok());
    }

    #[test]
    fn work_dropped_without_confirmation_refuses_successful_completion() {
        let shutdown = Arc::new(Shutdown::default());
        drop(shutdown.admit().unwrap());
        shutdown.close();
        assert_eq!(
            shutdown.wait(Instant::now()),
            Err(ShutdownError::Unconfirmed)
        );
    }
}
