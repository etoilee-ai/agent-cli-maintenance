//! Admission and confirmed completion of owned background work.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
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
}

#[derive(Default)]
pub struct Shutdown {
    state: Mutex<State>,
    changed: Condvar,
}

impl Shutdown {
    pub fn admit(self: &Arc<Self>) -> Result<Work, ShutdownError> {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        if state.closing {
            return Err(ShutdownError::Stopping);
        }
        state.pending += 1;
        Ok(Work {
            shutdown: self.clone(),
            confirmed: false,
            completion: None,
        })
    }

    pub fn close(&self) {
        self.state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .closing = true;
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
