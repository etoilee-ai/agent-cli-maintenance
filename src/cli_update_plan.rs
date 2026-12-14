//! Recognize the selected installation, never infer a package manager from PATH alone.

use std::path::{Path, PathBuf};

use crate::{CliUpdateCommand, CliUpdateMethod, CliUpdatePlan, CliUpdateReason, HostEnv};
use crate::{Installation, Target};
use crate::{cli, recipe::CliUpdate};

#[cfg(test)]
fn discover(host: &HostEnv, adapter: &Target<'static>) -> Installation {
    plan(host, *adapter)
}

#[cfg(unix)]
mod brew_launcher;
mod managed;
mod standalone;
use managed::{native, winget};

pub fn plan(host: &HostEnv, target: Target<'_>) -> Installation {
    let executable = cli::find_installed(host, &cli::search_dirs(host), &target.cli, target.recipe);
    let recipe = target.recipe;
    let mut found = Installation {
        method: None,
        plan: CliUpdatePlan {
            automatic: false,
            reason: Some(CliUpdateReason::Unsupported),
            commands: vec![],
        },
        program: None,
        args: vec![],
        executable,
        remove_env: vec![],
    };
    let Some(recipe) = recipe else { return found };
    found.plan.reason = Some(CliUpdateReason::UnknownInstallation);
    let selected_path = found
        .executable
        .as_ref()
        .and_then(|selected| Some((selected, selected.canonicalize().ok()?)));
    // Neither package-manager hints nor aliases confer permission to modify a bundle.
    #[cfg(target_os = "macos")]
    if found.executable.as_deref().is_some_and(|p| {
        crate::app_bundle::inside(p)
            || crate::app_bundle::managed(host, p)
            || crate::app_bundle::blocked_link(host, p)
    }) || selected_path.as_ref().is_some_and(|(_, real)| {
        crate::app_bundle::inside(real) || crate::app_bundle::managed(host, real)
    }) {
        if host.var_os(target.cli.override_variable).is_some() {
            found.plan.reason = Some(CliUpdateReason::CustomPath);
        }
        return found;
    }
    found.plan.commands = alternatives(recipe, target.cli.program);
    if let Some((selected, path)) = selected_path
        && !managed::vite_plus(host, selected, &path)
    {
        let package_path = npm_entry(selected, target.cli.program, recipe).unwrap_or(path.clone());
        if let Some((program, args, method)) = npm(host, &package_path, recipe)
            .or_else(|| brew(selected, &path, target.cli.program, recipe))
            .or_else(|| native(host, selected, recipe))
            .or_else(|| standalone::discover(host, selected, target))
            .or_else(|| cfg!(windows).then(|| winget(host, &path, recipe)).flatten())
        {
            let elevated =
                method == CliUpdateMethod::Winget && args.iter().any(|arg| arg == "machine");
            found.plan.automatic = cli::runnable(&program) && !elevated;
            let shown_program = if found.plan.automatic {
                program.as_path()
            } else {
                Path::new(match method {
                    CliUpdateMethod::Npm => {
                        if cfg!(windows) {
                            "npm.cmd"
                        } else {
                            "npm"
                        }
                    }
                    CliUpdateMethod::Homebrew => "brew",
                    CliUpdateMethod::Winget => "winget",
                    CliUpdateMethod::Native => target.cli.program,
                })
            };
            let mut upgrade = shown_program
                .to_str()
                .map(|_| display(shown_program, &args));
            if let Some(standalone) = recipe
                .standalone
                .filter(|_| method == CliUpdateMethod::Native)
            {
                upgrade = upgrade.and_then(|command| {
                    standalone::manual_command(host, target, standalone, command)
                });
                found.remove_env = standalone
                    .remove_env
                    .iter()
                    .map(|key| (*key).into())
                    .collect();
            }
            let command = upgrade.map(|upgrade| {
                if method == CliUpdateMethod::Homebrew {
                    format!(
                        "{} && {upgrade}",
                        display(shown_program, &["update".into(), "--force".into()])
                    )
                } else {
                    upgrade
                }
            });
            // A recognized selection replaces generic alternatives even when it has no
            // representable recovery command. Native execution keeps the exact OS values.
            found.plan.commands = command
                .into_iter()
                .map(|command| CliUpdateCommand { method, command })
                .collect();
            found.method = Some(method);
            found.plan.reason = if elevated {
                Some(CliUpdateReason::RequiresElevation)
            } else {
                (!found.plan.automatic).then_some(CliUpdateReason::MissingManager)
            };
            found.program = Some(program);
            found.args = args;
        }
    }
    if host.var_os(target.cli.override_variable).is_some() {
        found.plan.automatic = false;
        found.plan.reason = Some(CliUpdateReason::CustomPath);
    }
    found
}

/// npm's Windows entry is a regular .cmd file, not a symlink into the package. Match its actual
/// package entry before using that neighboring node_modules directory as installation evidence.
fn npm_shim(path: &Path, program: &str, recipe: CliUpdate) -> Option<PathBuf> {
    if path.extension()? != "cmd" {
        return None;
    }
    let package = path.parent()?.join("node_modules").join(recipe.npm_package);
    let metadata: serde_json::Value =
        serde_json::from_slice(&std::fs::read(package.join("package.json")).ok()?).ok()?;
    if metadata["name"] != recipe.npm_package {
        return None;
    }
    let entry = metadata["bin"]
        .as_str()
        .or_else(|| metadata["bin"][program].as_str())?;
    let entry_path = Path::new(entry);
    if entry_path.is_absolute()
        || entry_path
            .components()
            .any(|part| part == std::path::Component::ParentDir)
    {
        return None;
    }
    let reference = format!(
        "%dp0%\\node_modules\\{}\\{}",
        recipe.npm_package.replace('/', "\\"),
        entry.replace('/', "\\")
    );
    let shim = std::fs::read_to_string(path).ok()?;
    (shim.contains(&reference) && package.join(entry).is_file()).then(|| package.join(entry))
}

pub(crate) fn native_launcher(host: &HostEnv, launcher: &Path, target: Target<'_>) -> bool {
    target
        .recipe
        .is_some_and(|recipe| native(host, launcher, recipe).is_some())
        || standalone::discover(host, launcher, target).is_some()
}

pub(crate) fn npm_entry(selected: &Path, program: &str, recipe: CliUpdate) -> Option<PathBuf> {
    if selected
        .extension()
        .is_some_and(|extension| extension == "cmd")
    {
        return npm_shim(selected, program, recipe);
    }
    let bin = selected.parent()?;
    let modules = if cfg!(windows) {
        bin.join("node_modules")
    } else if bin.file_name()? == "bin" {
        bin.parent()?.join("lib/node_modules")
    } else {
        return None;
    };
    let package = modules.join(recipe.npm_package);
    let metadata: serde_json::Value =
        serde_json::from_slice(&std::fs::read(package.join("package.json")).ok()?).ok()?;
    if metadata["name"] != recipe.npm_package {
        return None;
    }
    let entry = metadata["bin"]
        .as_str()
        .or_else(|| metadata["bin"][program].as_str())?;
    let relative = Path::new(entry);
    if relative.is_absolute()
        || relative
            .components()
            .any(|part| part == std::path::Component::ParentDir)
    {
        return None;
    }
    let entry = package.join(relative);
    (entry.canonicalize().ok()? == selected.canonicalize().ok()?).then_some(entry)
}

fn alternatives(recipe: CliUpdate, program: &str) -> Vec<CliUpdateCommand> {
    let mut commands = vec![CliUpdateCommand {
        method: CliUpdateMethod::Npm,
        command: format!("npm install --global {}@latest", recipe.npm_package),
    }];
    if let Some(args) = recipe
        .native
        .map(|native| native.args)
        .or_else(|| recipe.standalone.map(|native| native.args))
    {
        commands.insert(
            0,
            CliUpdateCommand {
                method: CliUpdateMethod::Native,
                command: display(
                    Path::new(program),
                    &args.iter().map(|arg| (*arg).into()).collect::<Vec<_>>(),
                ),
            },
        );
    }
    if cfg!(windows)
        && let Some(id) = recipe.winget_id
    {
        commands.push(CliUpdateCommand {
            method: CliUpdateMethod::Winget,
            command: format!("winget upgrade --id {id} --exact --source winget"),
        });
    }
    if cfg!(target_os = "macos") {
        for cask in recipe.brew_casks {
            commands.push(CliUpdateCommand {
                method: CliUpdateMethod::Homebrew,
                command: format!("brew update --force && brew upgrade --cask {cask}"),
            });
        }
    }
    commands
}

fn npm(
    host: &HostEnv,
    path: &Path,
    recipe: CliUpdate,
) -> Option<(PathBuf, Vec<String>, CliUpdateMethod)> {
    let package = path.ancestors().find(|root| {
        root.ends_with(recipe.npm_package)
            && std::fs::read(root.join("package.json"))
                .ok()
                .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
                .is_some_and(|json| json["name"] == recipe.npm_package)
    })?;
    let modules = package
        .ancestors()
        .find(|root| root.file_name().is_some_and(|name| name == "node_modules"))?;
    let parent = modules.parent()?;
    let prefix = if cfg!(windows) {
        parent
    } else {
        if parent.file_name()? == "lib" {
            parent.parent()?
        } else {
            return None;
        }
    };
    let bin = if cfg!(windows) {
        prefix.to_path_buf()
    } else {
        prefix.join("bin")
    };
    let manager_name = if cfg!(windows) { "npm.cmd" } else { "npm" };
    let local = bin.join(manager_name);
    let program = if cli::runnable(&local) {
        local
    } else {
        cli::local_cli(
            host,
            &cli::AgentCli {
                program: "npm",
                override_variable: "",
                cmd_shim: true,
                native_npm_package: None,
            },
        )
        .unwrap_or(local)
    };
    Some((
        program,
        vec![
            "install".into(),
            "--global".into(),
            "--prefix".into(),
            dunce::simplified(prefix).to_string_lossy().into_owned(),
            format!("{}@latest", recipe.npm_package),
        ],
        CliUpdateMethod::Npm,
    ))
}

fn brew(
    selected: &Path,
    path: &Path,
    program: &str,
    recipe: CliUpdate,
) -> Option<(PathBuf, Vec<String>, CliUpdateMethod)> {
    if !cfg!(target_os = "macos") {
        return None;
    }
    let cask = path.ancestors().find(|root| {
        root.file_name()
            .is_some_and(|name| recipe.brew_casks.iter().any(|cask| name == *cask))
            && root
                .parent()
                .is_some_and(|parent| parent.ends_with("Caskroom"))
    })?;
    let prefix = cask.parent()?.parent()?;
    #[cfg(unix)]
    {
        let release = cask.join(path.strip_prefix(cask).ok()?.components().next()?);
        brew_launcher::follows(selected, &prefix.join("bin").join(program), &release)?;
    }
    #[cfg(not(unix))]
    let _ = (selected, program);
    Some((
        prefix.join("bin/brew"),
        vec![
            "upgrade".into(),
            "--cask".into(),
            cask.file_name()?.to_string_lossy().into_owned(),
        ],
        CliUpdateMethod::Homebrew,
    ))
}

fn display(program: &Path, args: &[String]) -> String {
    let words = std::iter::once(program.to_string_lossy().into_owned()).chain(args.iter().cloned());
    let command = words.map(|word| quote(&word)).collect::<Vec<_>>().join(" ");
    if cfg!(windows) {
        format!("& {command}")
    } else {
        command
    }
}

fn quote(word: &str) -> String {
    if cfg!(windows) {
        format!("'{}'", word.replace('\'', "''"))
    } else {
        format!("'{}'", word.replace('\'', "'\\''"))
    }
}

#[cfg(test)]
#[path = "cli_update_plan_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "cli_update_claude_tests.rs"]
mod claude_tests;

#[cfg(test)]
#[path = "cli_update_standalone_tests.rs"]
mod standalone_tests;

#[cfg(test)]
fn write_fixture_executable(path: impl AsRef<Path>, contents: &str) {
    let path = path.as_ref();
    std::fs::write(path, contents).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
}
