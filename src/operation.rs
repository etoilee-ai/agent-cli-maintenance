//! Caller-owned cancellation and admission, without process-wide signal handlers.
use std::sync::Arc;
use tokio::sync::watch;

use crate::{
    Error,
    shutdown::{Shutdown, ShutdownError},
};

#[derive(Clone)]
pub(crate) struct Control {
    pub shutdown: Arc<Shutdown>,
    pub stopping: watch::Receiver<bool>,
}

impl Control {
    pub fn detached() -> Self {
        Self {
            shutdown: Arc::default(),
            stopping: watch::channel(false).1,
        }
    }

    pub fn check(&self) -> Result<(), Error> {
        self.shutdown.check_admission()?;
        if *self.stopping.borrow() {
            return Err(ShutdownError::Stopping.into());
        }
        crate::options::check()?;
        crate::interrupt::check()
    }
}

pub(crate) async fn cancelled(stopping: &mut watch::Receiver<bool>) {
    while !*stopping.borrow_and_update() {
        if stopping.changed().await.is_err() {
            // Dropping a sender is not a cancellation request. Avoid a closed-channel busy loop.
            return std::future::pending().await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[tokio::test]
    async fn only_an_explicit_true_value_cancels_work() {
        let (cancel, mut stopping) = watch::channel(false);
        cancel.send_replace(false);
        assert!(
            tokio::time::timeout(Duration::from_millis(10), cancelled(&mut stopping))
                .await
                .is_err()
        );
        cancel.send_replace(true);
        drop(cancel);
        tokio::time::timeout(Duration::from_secs(1), cancelled(&mut stopping))
            .await
            .unwrap();

        let (sender, mut stopping) = watch::channel(false);
        drop(sender);
        assert!(
            tokio::time::timeout(Duration::from_millis(10), cancelled(&mut stopping))
                .await
                .is_err()
        );
    }
}
