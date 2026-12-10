//! A refresh error can come from an unrelated tap. Read the selected cask and
//! launcher before deciding whether it is safe to use the remaining catalog.
use std::sync::Arc;

use crate::{HostEnv, shutdown::Shutdown};
use serde::Deserialize;
use tokio::{sync::watch, time::Instant};

use super::execute_with_output;
use crate::{Error, Installation, Target, Version, parse_version};

#[derive(Deserialize)]
struct Catalog {
    casks: Vec<Cask>,
}

#[derive(Deserialize)]
struct Cask {
    token: String,
    version: Version,
}

pub(super) async fn confirm_upgrade(
    installation: &Installation,
    target: Target<'_>,
    host: &HostEnv,
    shutdown: &Arc<Shutdown>,
    stopping: watch::Receiver<bool>,
    deadline: Instant,
) -> Result<(), Error> {
    let cask = installation
        .args
        .last()
        .expect("Homebrew plan contains the cask token");
    let mut query = installation.clone();
    query.args = vec![
        "info".into(),
        "--json=v2".into(),
        "--cask".into(),
        cask.clone(),
    ];
    let mut stdout = Vec::new();
    let outcome = execute_with_output(
        &query,
        host,
        shutdown,
        stopping.clone(),
        deadline.saturating_duration_since(Instant::now()),
        Some(&mut stdout),
    )
    .await?;
    read_succeeded(outcome)?;
    let catalog = serde_json::from_slice::<Catalog>(&stdout).ok();
    let candidate = catalog
        .as_ref()
        .and_then(|catalog| match catalog.casks.as_slice() {
            [entry] if entry.token == *cask => Some(&entry.version),
            _ => None,
        })
        .ok_or_else(|| {
            Error::Message(format!("Cannot confirm the Homebrew candidate for {cask}"))
        })?;

    query.program.clone_from(&installation.executable);
    query.args = vec!["--version".into()];
    stdout.clear();
    let remaining = deadline.saturating_duration_since(Instant::now());
    let outcome = execute_with_output(
        &query,
        host,
        shutdown,
        stopping,
        remaining.min(crate::probe::VERSION_TIMEOUT),
        Some(&mut stdout),
    )
    .await?;
    read_succeeded(outcome)?;
    let installed = target
        .recipe
        .and_then(|recipe| parse_version(&stdout, recipe.version))
        .ok_or_else(|| Error::Message(format!("Cannot confirm the installed version of {cask}")))?;
    if !candidate.cmp_precedence(&installed).is_gt() {
        return Err(Error::Message(format!(
            "Homebrew candidate {cask} {candidate} is not newer than the selected CLI {installed}"
        )));
    }
    Ok(())
}

fn read_succeeded(outcome: super::Outcome) -> Result<(), Error> {
    if outcome.timed_out {
        return Err(Error::TimedOut);
    }
    if !outcome.success {
        return Err(Error::Message(outcome.detail));
    }
    Ok(())
}
