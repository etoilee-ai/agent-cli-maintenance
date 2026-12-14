//! A plan reference records what a host selected before handing work to another process.
mod manager;

use crate::identity::{NativePath, file_identity, identity_key, npm_payloads};
use std::path::PathBuf;

use crate::UpdatePlan;
use crate::{CliUpdateMethod, HostEnv};
use sha2::{Digest, Sha256};

use crate::{Error, Installation, Target, cli_update_plan, plan};

pub fn plan_update(host: &HostEnv, target: Target<'_>) -> UpdatePlan {
    with_verifier(host, target, &mut Default::default())
}

pub(crate) fn with_verifier(
    host: &HostEnv,
    target: Target<'_>,
    verifier: &mut crate::app_bundle::Verifier,
) -> UpdatePlan {
    let installation = plan(host, target);
    let target_key = binding(host, target, &installation).map(|binding| binding.key);
    let evidence = if installation.plan.automatic {
        Default::default()
    } else {
        installation
            .executable
            .as_deref()
            .map(|path| verifier.evidence(host, target, path))
            .unwrap_or_default()
    };
    UpdatePlan {
        application_owner: evidence.owner,
        desktop: evidence.desktop,
        installation,
        target_key,
    }
}

struct Binding {
    key: String,
    // Keep the exact path fingerprinted by this check for native process creation.
    resolved_program: PathBuf,
}

fn binding(host: &HostEnv, target: Target<'_>, installation: &Installation) -> Option<Binding> {
    if !installation.plan.automatic {
        return None;
    }
    let launcher = installation.executable.as_deref()?;
    let manager = installation.program.as_deref()?;
    let method = installation.execution_method()?;
    // On Windows an npm .cmd launcher can stay put while its package entry is redirected.
    let package_entry = if method == CliUpdateMethod::Npm {
        cli_update_plan::npm_entry(launcher, target.cli.program, target.recipe?)
    } else {
        None
    };
    let package = package_entry
        .as_deref()
        .map(file_identity)
        .transpose()
        .ok()?;
    let selected = file_identity(launcher).ok()?;
    let node = crate::launch::node_identity(host, launcher, package_entry.as_deref()).ok()?;
    let npm_node = if method == CliUpdateMethod::Npm {
        crate::launch::npm_node_identity(host, manager, launcher).ok()?
    } else {
        None
    };
    let identified = manager::identify(manager, method, host)?;
    let resolved_program = identified.path();
    if method == CliUpdateMethod::Native && resolved_program != selected.0 {
        return None;
    }
    let payloads = if method == CliUpdateMethod::Npm {
        npm_payloads(
            host,
            package_entry.as_deref().unwrap_or(&selected.0),
            target.recipe?,
        )?
    } else {
        vec![]
    };
    let config = crate::config_path(
        host,
        target.config_variable,
        target.default_config_directory,
    );
    let payload_keys: Vec<_> = payloads
        .iter()
        .map(|(path, identity)| (NativePath(path), identity.as_ref().map(identity_key)))
        .collect();
    let binding = (
        target.cli.program,
        method,
        NativePath(launcher),
        identity_key(&selected),
        node.as_ref()
            .map(|(path, id)| (NativePath(path), identity_key(id))),
        npm_node
            .as_ref()
            .map(|(path, id)| (NativePath(path), identity_key(id))),
        package.as_ref().map(identity_key),
        payload_keys,
        NativePath(manager),
        &identified,
        &installation.args,
        &installation.plan.commands,
        NativePath(&host.home),
        NativePath(&config),
    );
    // Length-delimited JSON values keep whitespace and argument boundaries distinct.
    let bytes = serde_json::to_vec(&binding).ok()?;
    Some(Binding {
        key: format!("{:x}", Sha256::digest(bytes)),
        resolved_program: resolved_program.to_owned(),
    })
}

pub(crate) fn matching(
    host: &HostEnv,
    target: Target<'_>,
    expected: &str,
) -> Result<Installation, Error> {
    let mut current = plan(host, target);
    let binding = binding(host, target, &current)
        .filter(|binding| binding.key == expected)
        .ok_or(Error::TargetChanged)?;
    if current.execution_method() == Some(CliUpdateMethod::Native) {
        current.program = Some(binding.resolved_program);
    }
    Ok(current)
}
