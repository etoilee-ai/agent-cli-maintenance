//! Admission spans submission through worker cleanup, independently of observing its result.
use super::{Cancellation, CloseRegistration};
use crate::{
    Error,
    shutdown::{Shutdown, ShutdownError, Work},
};
use std::sync::Arc;

pub(super) struct Lifecycle {
    pub gate: Arc<Shutdown>,
    stopping: Arc<Shutdown>,
    parent: Option<Arc<Shutdown>>,
    _parent_link: Option<CloseRegistration>,
}
impl Lifecycle {
    pub fn wait(&self, deadline: std::time::Instant) -> Result<(), ShutdownError> {
        self.gate.wait(deadline)?;
        if self.status().unconfirmed {
            Err(ShutdownError::Unconfirmed)
        } else {
            Ok(())
        }
    }
    pub fn status(&self) -> crate::shutdown::ShutdownStatus {
        let mut status = self.gate.status();
        if let Some(parent) = &self.parent {
            let parent = parent.status();
            status.closing |= parent.closing;
            status.unconfirmed |= parent.unconfirmed;
        }
        status
    }
    pub fn new(parent: Option<Arc<Shutdown>>) -> Arc<Self> {
        let gate: Arc<Shutdown> = Arc::default();
        let stopping: Arc<Shutdown> = Arc::default();
        let link = parent.as_ref().map(|parent| {
            let gate = gate.clone();
            let stopping = stopping.clone();
            parent.on_close(move || {
                gate.close();
                stopping.close();
            })
        });
        Arc::new(Self {
            gate,
            stopping,
            parent,
            _parent_link: link,
        })
    }
    pub fn close_and_cancel(&self) {
        self.gate.close();
        self.stopping.close();
    }
    pub fn admit(&self, caller: &Cancellation) -> Result<Admission, ShutdownError> {
        let work = self.gate.admit().map_err(|error| {
            if self.status().unconfirmed {
                ShutdownError::Unconfirmed
            } else {
                error
            }
        })?;
        let parent = match self.parent.as_ref().map(|p| p.admit()).transpose() {
            Ok(parent) => parent,
            Err(error) => {
                work.confirm();
                return Err(error);
            }
        };
        let cancellation = Cancellation::default();
        let caller_link = caller.link(cancellation.clone());
        let child = cancellation.clone();
        let client_link = self.stopping.on_close(move || child.cancel());
        Ok(Admission {
            work,
            parent,
            cancellation,
            _links: [caller_link, client_link],
        })
    }
}
pub(super) struct Admission {
    work: Work,
    parent: Option<Work>,
    pub cancellation: Cancellation,
    _links: [CloseRegistration; 2],
}
impl Admission {
    pub fn finish<T>(self, result: &Result<T, Error>) {
        // Contextual errors must retain the failure to confirm cleanup at every scope.
        if !matches!(result, Err(error) if matches!(error.root(), Error::Shutdown(ShutdownError::Unconfirmed)))
        {
            self.work.confirm();
            if let Some(parent) = self.parent {
                parent.confirm();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        Error, HostEnv, MaintenanceClient, OperationOptions,
        shutdown::{Shutdown, ShutdownError},
    };
    use std::{
        sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
            mpsc,
        },
        time::{Duration, Instant},
    };

    #[test]
    fn cleanup_failure_survives_environment_changes_and_client_replacement() {
        let parent = Arc::new(Shutdown::default());
        let client = MaintenanceClient::with_shutdown(HostEnv::default(), parent.clone());
        let retired = MaintenanceClient::with_shutdown(HostEnv::default(), parent.clone());
        retired.request_shutdown();
        let derived = client.with_environment(HostEnv::default());
        let admission = derived
            .lifecycle
            .admit(&super::Cancellation::default())
            .unwrap();
        assert_eq!(client.status().pending, 1);
        admission.finish::<()>(&Err(
            Error::Shutdown(ShutdownError::Unconfirmed).at_stage(crate::Stage::Update)
        ));
        for client in [
            client,
            derived,
            retired,
            MaintenanceClient::with_shutdown(HostEnv::default(), parent.clone()),
        ] {
            assert!(client.status().unconfirmed);
            assert_eq!(client.check_admission(), Err(ShutdownError::Unconfirmed));
            assert_eq!(
                client.wait_closed(Instant::now()),
                Err(ShutdownError::Unconfirmed)
            );
            assert!(
                matches!(client.plan_update(crate::providers::CODEX, &Default::default()),
                Err(error) if matches!(error.root(), Error::Shutdown(ShutdownError::Unconfirmed)))
            );
        }
        assert_eq!(parent.check_admission(), Err(ShutdownError::Unconfirmed));
        MaintenanceClient::new(HostEnv::default())
            .check_admission()
            .unwrap();
    }

    #[test]
    fn panic_blocks_queued_workers_before_their_callbacks_start() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .max_blocking_threads(1)
            .build()
            .unwrap();
        let client = MaintenanceClient::new(HostEnv::default());
        let (release, blocked) = mpsc::channel();
        let (ready, started) = mpsc::channel();
        runtime.block_on(async {
            let failed = client
                .spawn(
                    OperationOptions::default(),
                    move |_, _| -> Result<(), Error> {
                        ready.send(()).unwrap();
                        blocked.recv_timeout(Duration::from_secs(5)).unwrap();
                        panic!("controlled worker panic");
                    },
                )
                .unwrap();
            started.recv_timeout(Duration::from_secs(2)).unwrap();
            let ran = Arc::new(AtomicBool::new(false));
            let observed = ran.clone();
            let queued = client
                .spawn(OperationOptions::default(), move |_, _| {
                    observed.store(true, Ordering::SeqCst);
                    Ok(())
                })
                .unwrap();
            release.send(()).unwrap();
            let error = failed.wait().await.unwrap_err();
            assert!(matches!(error.stage(), Some(crate::Stage::Cleanup)));
            assert!(matches!(
                error.root(),
                Error::Shutdown(ShutdownError::Unconfirmed)
            ));
            assert!(matches!(
                queued.wait().await.unwrap_err().root(),
                Error::Shutdown(ShutdownError::Unconfirmed)
            ));
            assert!(!ran.load(Ordering::SeqCst));
            assert!(client.status().unconfirmed);
        });
    }

    #[test]
    fn ordinary_errors_leave_the_scope_usable() {
        let client = MaintenanceClient::new(HostEnv::default());
        let admission = client
            .lifecycle
            .admit(&super::Cancellation::default())
            .unwrap();
        admission.finish::<()>(&Err(Error::Busy));
        client.check_admission().unwrap();
        assert!(!client.status().unconfirmed);
    }

    #[test]
    fn queued_workers_are_counted_and_never_run_after_shutdown() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .max_blocking_threads(1)
            .build()
            .unwrap();
        let client = MaintenanceClient::new(HostEnv::default());
        let (release, blocked) = mpsc::channel();
        let (ready, started) = mpsc::channel();
        let blocker = runtime.spawn_blocking(move || {
            ready.send(()).unwrap();
            blocked.recv_timeout(Duration::from_secs(5)).unwrap();
        });
        started.recv_timeout(Duration::from_secs(2)).unwrap();
        let ran = Arc::new(AtomicBool::new(false));
        runtime.block_on(async {
            let observed = ran.clone();
            let handle = client
                .spawn(OperationOptions::default(), move |_, _| {
                    observed.store(true, Ordering::SeqCst);
                    Ok(())
                })
                .unwrap();
            assert_eq!(
                client
                    .shutdown(Instant::now() + Duration::from_millis(30))
                    .await,
                Err(ShutdownError::Unconfirmed)
            );
            assert!(
                client
                    .spawn(OperationOptions::default(), |_, _| Ok(()))
                    .is_err()
            );
            release.send(()).unwrap();
            blocker.await.unwrap();
            assert!(matches!(
                handle.wait().await.unwrap_err().root(),
                Error::Shutdown(ShutdownError::Stopping)
            ));
            client
                .shutdown(Instant::now() + Duration::from_secs(2))
                .await
                .unwrap();
        });
        assert!(!ran.load(Ordering::SeqCst));
    }

    #[test]
    fn client_shutdown_is_local_and_parent_shutdown_reaches_every_child() {
        let parent = Arc::new(Shutdown::default());
        let first = MaintenanceClient::with_shutdown(HostEnv::default(), parent.clone());
        let second = MaintenanceClient::with_shutdown(HostEnv::default(), parent.clone());
        let caller = super::Cancellation::default();
        let a = first.lifecycle.admit(&caller).unwrap();
        let b = second.lifecycle.admit(&caller).unwrap();
        first.request_shutdown();
        assert!(a.cancellation.is_cancelled());
        assert!(!b.cancellation.is_cancelled());
        assert!(!caller.is_cancelled());
        assert!(!parent.is_closing());
        assert_eq!(parent.wait(Instant::now()), Err(ShutdownError::Unconfirmed));
        a.finish(&Ok(()));
        parent.close();
        assert!(b.cancellation.is_cancelled());
        assert!(second.lifecycle.admit(&caller).is_err());
        b.finish(&Ok(()));
        parent.wait(Instant::now()).unwrap();
        let late = MaintenanceClient::with_shutdown(HostEnv::default(), parent);
        assert!(late.lifecycle.admit(&caller).is_err());
    }

    #[test]
    fn dropped_handles_and_contextual_cleanup_failure_cannot_hide_work() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let client = MaintenanceClient::new(HostEnv::default());
        let (ready, started) = mpsc::channel();
        let (release, blocked) = mpsc::channel();
        runtime.block_on(async {
            let handle = client
                .spawn(
                    OperationOptions::default(),
                    move |_, _| -> Result<(), Error> {
                        ready.send(()).unwrap();
                        blocked.recv_timeout(Duration::from_secs(5)).unwrap();
                        Err(Error::Shutdown(ShutdownError::Unconfirmed)
                            .at_stage(crate::Stage::Update))
                    },
                )
                .unwrap();
            started.recv_timeout(Duration::from_secs(2)).unwrap();
            drop(handle);
            assert_eq!(
                client
                    .shutdown(Instant::now() + Duration::from_millis(30))
                    .await,
                Err(ShutdownError::Unconfirmed)
            );
            release.send(()).unwrap();
            assert_eq!(
                client
                    .shutdown(Instant::now() + Duration::from_secs(2))
                    .await,
                Err(ShutdownError::Unconfirmed)
            );
        });
    }
}
