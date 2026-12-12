//! Per-operation budgets. The synchronous operation scope also covers its current-thread runtime.
use std::{
    cell::RefCell,
    time::{Duration, Instant},
};

/// Phase budgets. Cleanup has its own allowance even after an operation deadline expires.
#[derive(Clone, Debug)]
pub struct Timeouts {
    pub probe: Duration,
    pub authentication: Duration,
    pub update: Duration,
    pub install: Duration,
    pub login: Duration,
    pub cleanup: Duration,
    /// Optional total budget, including callbacks. Callbacks must return cooperatively.
    pub total: Option<Duration>,
}
impl Default for Timeouts {
    fn default() -> Self {
        Self {
            probe: Duration::from_secs(if cfg!(windows) { 10 } else { 3 }),
            authentication: Duration::from_secs(10),
            update: Duration::from_secs(180),
            install: Duration::from_secs(300),
            login: Duration::from_secs(300),
            cleanup: Duration::from_secs(5),
            total: None,
        }
    }
}
impl From<crate::TimeoutOptions> for Timeouts {
    fn from(options: crate::TimeoutOptions) -> Self {
        let millis = |value: std::num::NonZeroU32| Duration::from_millis(value.get().into());
        let defaults = Self::default();
        Self {
            probe: options.probe_ms.map_or(defaults.probe, millis),
            authentication: options
                .authentication_ms
                .map_or(defaults.authentication, millis),
            update: options.update_ms.map_or(defaults.update, millis),
            install: options.install_ms.map_or(defaults.install, millis),
            login: options.login_ms.map_or(defaults.login, millis),
            cleanup: options.cleanup_ms.map_or(defaults.cleanup, millis),
            total: options.total_ms.map(millis),
        }
    }
}

#[derive(Clone)]
struct Context {
    use_launcher_probe_default: bool,
    timeouts: Timeouts,
    deadline: Option<Instant>,
}
thread_local! { static CURRENT: RefCell<Option<Context>> = const { RefCell::new(None) }; }
struct Scope(Option<Context>);
impl Drop for Scope {
    fn drop(&mut self) {
        CURRENT.with(|slot| {
            slot.replace(self.0.take());
        });
    }
}

/// Apply CLI overrides to a synchronous operation on this thread, preserving launcher-specific
/// probe defaults. MaintenanceClient operations set their own scope from OperationOptions.
pub fn with_timeouts<T>(
    overrides: crate::TimeoutOptions,
    run: impl FnOnce() -> Result<T, crate::Error>,
) -> Result<T, crate::Error> {
    let use_launcher_probe_default = overrides.probe_ms.is_none();
    scoped(&overrides.into(), use_launcher_probe_default, run)
}

pub(crate) fn scope<T>(
    timeouts: &Timeouts,
    run: impl FnOnce() -> Result<T, crate::Error>,
) -> Result<T, crate::Error> {
    scoped(timeouts, false, run)
}

fn scoped<T>(
    timeouts: &Timeouts,
    use_launcher_probe_default: bool,
    run: impl FnOnce() -> Result<T, crate::Error>,
) -> Result<T, crate::Error> {
    for duration in [
        timeouts.probe,
        timeouts.authentication,
        timeouts.update,
        timeouts.install,
        timeouts.login,
        timeouts.cleanup,
    ] {
        if Instant::now().checked_add(duration).is_none() {
            return Err(crate::Error::Message(
                "phase timeout is out of range".into(),
            ));
        }
    }
    let deadline = timeouts
        .total
        .map(|duration| {
            Instant::now()
                .checked_add(duration)
                .ok_or_else(|| crate::Error::Message("operation timeout is out of range".into()))
        })
        .transpose()?;
    let _scope = Scope(CURRENT.with(|slot| {
        slot.replace(Some(Context {
            timeouts: timeouts.clone(),
            use_launcher_probe_default,
            deadline,
        }))
    }));
    check()?;
    let result = run();
    // Completion wins a late deadline, just as it wins late cancellation. Preserve
    // verified facts and cleanup failures; deadlines are enforced before/during work.
    if matches!(&result, Err(error) if !matches!(error.root(), crate::Error::Shutdown(_))) {
        check()?;
    }
    result
}
pub(crate) fn check() -> Result<(), crate::Error> {
    if CURRENT.with(|slot| {
        slot.borrow()
            .as_ref()
            .and_then(|c| c.deadline)
            .is_some_and(|deadline| Instant::now() >= deadline)
    }) {
        Err(crate::Error::TimedOut)
    } else {
        Ok(())
    }
}
pub(crate) fn budget(default: Duration, select: impl FnOnce(&Timeouts) -> Duration) -> Duration {
    CURRENT.with(|slot| match slot.borrow().as_ref() {
        None => default,
        Some(context) => {
            let phase = select(&context.timeouts);
            context.deadline.map_or(phase, |deadline| {
                phase.min(deadline.saturating_duration_since(Instant::now()))
            })
        }
    })
}
pub(crate) fn probe(default: Duration) -> Duration {
    if CURRENT.with(|slot| {
        slot.borrow()
            .as_ref()
            .is_some_and(|c| c.use_launcher_probe_default)
    }) {
        remaining(default)
    } else {
        budget(default, |t| t.probe)
    }
}
pub(crate) fn remaining(default: Duration) -> Duration {
    budget(default, |_| default)
}
pub(crate) fn cleanup() -> Duration {
    CURRENT.with(|slot| {
        slot.borrow()
            .as_ref()
            .map_or(Duration::from_secs(5), |c| c.timeouts.cleanup)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scopes_restore_budgets_after_success_and_unwind() {
        let options = Timeouts {
            probe: Duration::from_millis(7),
            ..Default::default()
        };
        scope(&options, || {
            assert_eq!(
                budget(Duration::from_secs(1), |t| t.probe),
                Duration::from_millis(7)
            );
            let _ = std::panic::catch_unwind(|| {
                let _: Result<(), crate::Error> = scope(&Timeouts::default(), || panic!("fixture"));
            });
            assert_eq!(
                budget(Duration::from_secs(1), |t| t.probe),
                Duration::from_millis(7)
            );
            Ok(())
        })
        .unwrap();
        assert_eq!(
            budget(Duration::from_secs(1), |t| t.probe),
            Duration::from_secs(1)
        );
    }
}

#[cfg(test)]
mod completion_tests {
    use super::*;
    #[test]
    fn a_completed_result_survives_a_late_total_deadline() {
        let timeouts = Timeouts {
            total: Some(Duration::from_millis(1)),
            ..Default::default()
        };
        let result = scope(&timeouts, || {
            // Simulate descheduling after obtaining verified facts but before returning them.
            std::thread::sleep(Duration::from_millis(5));
            Ok("verified facts")
        })
        .unwrap();
        assert_eq!(result, "verified facts");
        let unfinished = scope(&timeouts, || {
            std::thread::sleep(Duration::from_millis(5));
            check()?;
            Ok(())
        });
        assert!(matches!(unfinished, Err(crate::Error::TimedOut)));
    }
}
