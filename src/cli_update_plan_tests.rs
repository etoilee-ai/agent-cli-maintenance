use super::*;

fn recipe() -> CliUpdate {
    crate::providers::CODEX.recipe.unwrap()
}

fn installation() -> (tempfile::TempDir, HostEnv, Target<'static>, PathBuf) {
    let temp = tempfile::tempdir().unwrap();
    let prefix = temp.path().join("node with 'quotes'");
    let modules = if cfg!(windows) {
        prefix.join("node_modules")
    } else {
        prefix.join("lib/node_modules")
    };
    let package = modules.join("@openai/codex");
    std::fs::create_dir_all(package.join("bin")).unwrap();
    std::fs::write(package.join("package.json"), r#"{"name":"@openai/codex"}"#).unwrap();
    let executable = package.join("bin/codex.js");
    write_fixture_executable(&executable, "");
    let bin = if cfg!(windows) {
        prefix.clone()
    } else {
        prefix.join("bin")
    };
    std::fs::create_dir_all(&bin).unwrap();
    let manager = bin.join(if cfg!(windows) { "npm.cmd" } else { "npm" });
    write_fixture_executable(manager, "");
    let host = HostEnv {
        home: temp.path().into(),
        vars: Default::default(),
    };
    let adapter = crate::providers::CODEX;
    (temp, host, adapter, executable)
}

#[test]
fn npm_updates_the_selected_prefix_and_quotes_manual_commands() {
    let (_temp, host, _adapter, executable) = installation();
    let recipe = recipe();
    let (manager, args, method) = npm(&host, &executable.canonicalize().unwrap(), recipe).unwrap();
    assert_eq!(method, CliUpdateMethod::Npm);
    assert_eq!(args[2], "--prefix");
    assert!(args[3].contains("node with 'quotes'"));
    #[cfg(windows)]
    {
        let argument = Path::new(&args[3]);
        // TEMP may use an 8.3 alias for the profile. Check the directory identity
        // independently of its spelling, and the ordinary drive prefix npm accepts.
        assert_eq!(
            argument.canonicalize().unwrap(),
            host.home.join("node with 'quotes'").canonicalize().unwrap()
        );
        assert!(!args[3].starts_with(r"\\?\"));
    }
    assert_eq!(args[4], "@openai/codex@latest");
    let shown = display(&manager, &args);
    assert!(shown.contains(if cfg!(windows) {
        "''quotes''"
    } else {
        "'\\''quotes'\\''"
    }));
}

#[test]
fn custom_paths_are_manual_even_when_the_package_is_recognized() {
    let (_temp, mut host, adapter, executable) = installation();
    host.vars.insert(
        "AGENT_CLI_CODEX_PATH".into(),
        executable.to_string_lossy().into_owned().into(),
    );
    let found = discover(&host, &adapter);
    assert!(!found.plan.automatic);
    assert_eq!(found.plan.reason, Some(CliUpdateReason::CustomPath));
    assert_eq!(found.plan.commands.len(), 1);
    assert!(found.plan.commands[0].command.contains("--prefix"));
}

#[test]
fn an_unknown_installation_does_not_guess_an_automatic_updater() {
    let (_temp, mut host, adapter, executable) = installation();
    std::fs::write(
        executable
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join("package.json"),
        r#"{"name":"other"}"#,
    )
    .unwrap();
    host.vars.insert(
        "AGENT_CLI_CODEX_PATH".into(),
        executable.to_string_lossy().into_owned().into(),
    );
    let found = discover(&host, &adapter);
    assert!(!found.plan.automatic);
    assert!(found.program.is_none());
    assert!(
        found
            .plan
            .commands
            .iter()
            .all(|command| !command.command.contains("--prefix"))
    );
}

#[cfg(target_os = "macos")]
#[test]
fn homebrew_is_identified_by_the_selected_cask_and_its_own_prefix() {
    let temp = tempfile::tempdir().unwrap();
    for (root, arch) in [("opt/homebrew", "aarch64"), ("usr/local", "x86_64")] {
        let prefix = temp.path().join(root);
        let path = prefix.join(format!("Caskroom/codex/0.169.0/codex-{arch}-apple-darwin"));
        let (program, args, method) =
            brew(&prefix.join("bin/codex"), &path, "codex", recipe()).unwrap();
        assert_eq!(program, prefix.join("bin/brew"));
        assert_eq!(args, ["upgrade", "--cask", "codex"]);
        assert_eq!(method, CliUpdateMethod::Homebrew);
    }
}

#[test]
fn a_windows_npm_shim_must_reference_the_matching_package_entry() {
    let temp = tempfile::tempdir().unwrap();
    let package = temp.path().join("node_modules/@openai/codex");
    std::fs::create_dir_all(package.join("bin")).unwrap();
    std::fs::write(
        package.join("package.json"),
        r#"{"name":"@openai/codex","bin":{"codex":"bin/codex.js"}}"#,
    )
    .unwrap();
    std::fs::write(package.join("bin/codex.js"), "").unwrap();
    let shim = temp.path().join("codex.cmd");
    let recipe = recipe();
    std::fs::write(
        &shim,
        r#"@echo off
"%dp0%\node_modules\@openai\codex\bin\codex.js" %*"#,
    )
    .unwrap();
    assert_eq!(
        npm_shim(&shim, "codex", recipe),
        Some(package.join("bin/codex.js"))
    );
    std::fs::write(&shim, "@echo unrelated executable").unwrap();
    assert!(npm_shim(&shim, "codex", recipe).is_none());
}

#[test]
fn manual_recovery_never_names_a_missing_package_manager_executable() {
    let (_temp, mut host, adapter, executable) = installation();
    let recipe = recipe();
    let (manager, _, _) = npm(&host, &executable, recipe).unwrap();
    std::fs::remove_file(&manager).unwrap();
    host.vars.insert(
        "AGENT_CLI_CODEX_PATH".into(),
        executable.to_string_lossy().into_owned().into(),
    );
    let plan = discover(&host, &adapter).plan;
    assert!(
        !plan.commands[0]
            .command
            .starts_with(&display(&manager, &[])),
        "manual recovery must use a shell-resolvable manager when the detected program is missing"
    );
    assert!(plan.commands[0].command.contains("--prefix"));
}

#[cfg(unix)]
#[test]
fn vite_plus_launcher_pointing_into_an_npm_layout_requires_manual_update() {
    let (_temp, mut host, adapter, executable) = installation();
    let bin = host.home.join(".vite-plus/bin");
    std::fs::create_dir_all(&bin).unwrap();
    std::os::unix::fs::symlink(executable, bin.join("codex")).unwrap();
    host.vars
        .insert("PATH".into(), bin.to_string_lossy().into_owned().into());
    assert!(!discover(&host, &adapter).plan.automatic);
}

#[test]
fn swapping_only_the_npm_platform_binary_invalidates_its_plan() {
    let (_temp, mut host, adapter, entry) = installation();
    let recipe = recipe();
    let package = entry.parent().unwrap().parent().unwrap();
    let modules = package.parent().unwrap().parent().unwrap();
    let bin = if cfg!(windows) {
        modules.parent().unwrap().to_owned()
    } else {
        modules.parent().unwrap().parent().unwrap().join("bin")
    };
    host.vars
        .insert("PATH".into(), bin.display().to_string().into());
    std::fs::write(
        package.join("package.json"),
        r#"{"name":"@openai/codex","bin":{"codex":"bin/codex.js"}}"#,
    )
    .unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&entry, bin.join("codex")).unwrap();
    #[cfg(windows)]
    std::fs::write(
        bin.join("codex.cmd"),
        r#""%dp0%\node.exe" "%dp0%\node_modules\@openai\codex\bin\codex.js" %*"#,
    )
    .unwrap();
    let (alias, binary) = recipe.npm_platform_binaries[0];
    let nested = package.join("node_modules").join(alias);
    let hoisted = modules.join(alias);
    let target = adapter;
    let mut previous = crate::plan_update(&host, target)
        .target_key
        .expect("missing payload repair plan");
    for root in [package.to_path_buf(), hoisted, nested] {
        let payload = root.join(binary);
        std::fs::create_dir_all(payload.parent().unwrap()).unwrap();
        if root != package {
            std::fs::write(root.join("package.json"), r#"{}"#).unwrap();
        }
        std::fs::write(&payload, "old payload").unwrap();
        let key = crate::plan_update(&host, target).target_key.unwrap();
        assert!(matches!(
            crate::planned_update::matching(&host, target, &previous),
            Err(crate::Error::TargetChanged)
        ));
        assert_ne!(previous, key);
        let replaced = payload.with_extension("bak");
        std::fs::rename(&payload, &replaced).unwrap();
        std::fs::copy(&replaced, payload).unwrap();
        assert!(matches!(
            crate::planned_update::matching(&host, target, &key),
            Err(crate::Error::TargetChanged)
        ));
        previous = crate::plan_update(&host, target).target_key.unwrap();
    }
}

#[cfg(unix)]
#[test]
fn non_executable_local_npm_falls_back_without_changing_prefix() {
    use std::os::unix::fs::PermissionsExt;
    let (_temp, mut host, _adapter, entry) = installation();
    let prefix = host.home.join("node with 'quotes'");
    std::fs::set_permissions(
        prefix.join("bin/npm"),
        std::fs::Permissions::from_mode(0o644),
    )
    .unwrap();
    let other = host.home.join("working-bin");
    std::fs::create_dir(&other).unwrap();
    write_fixture_executable(other.join("npm"), "working");
    host.vars
        .insert("PATH".into(), other.to_str().unwrap().into());
    let (manager, args, _) = npm(&host, &entry, recipe()).unwrap();
    assert_eq!(manager, other.join("npm"));
    assert_eq!(args[3], prefix.to_str().unwrap());
}

#[test]
fn resolve_prefers_the_launchers_node_and_binds_it_to_the_reviewed_plan() {
    let (_temp, host, target, entry) = installation();
    let prefix = host.home.join("node with 'quotes'");
    let bin = if cfg!(windows) {
        prefix
    } else {
        prefix.join("bin")
    };
    std::fs::write(
        entry
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join("package.json"),
        r#"{"name":"@openai/codex","bin":{"codex":"bin/codex.js"}}"#,
    )
    .unwrap();
    std::fs::write(&entry, "#!/usr/bin/env node\n").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&entry, bin.join("codex")).unwrap();
    #[cfg(windows)]
    std::fs::write(
        bin.join("codex.cmd"),
        r#""%dp0%\node.exe" "%dp0%\node_modules\@openai\codex\bin\codex.js" %*"#,
    )
    .unwrap();
    let other = host.home.join("other");
    std::fs::create_dir(&other).unwrap();
    let name = cli::executable_name("node");
    write_fixture_executable(other.join(&name), "wrong");
    let node = bin.join(&name);
    write_fixture_executable(&node, "right");
    let host = cli::with_search_dirs(host, &[other, bin.clone()]).unwrap();
    let facts = crate::launch::resolve(&host, target, None).unwrap();
    assert_eq!(facts.method, Some(CliUpdateMethod::Npm));
    assert_eq!(facts.node, Some(node.clone()));
    assert_eq!(facts.path_prepend, [bin]);
    assert_eq!(facts.problem, None);
    let key = crate::plan_update(&host, target).target_key.unwrap();
    std::fs::rename(&node, node.with_extension("old")).unwrap();
    write_fixture_executable(node, "right");
    assert!(matches!(
        crate::planned_update::matching(&host, target, &key),
        Err(crate::Error::TargetChanged)
    ));
}

#[cfg(unix)]
#[test]
fn a_fallback_npm_binds_its_own_node_even_when_the_cli_uses_a_different_one() {
    let (_temp, host, target, entry) = installation();
    let bin = host.home.join("node with 'quotes'/bin");
    std::fs::remove_file(bin.join("npm")).unwrap();
    std::fs::write(&entry, "#!/usr/bin/env node\n").unwrap();
    std::os::unix::fs::symlink(entry, bin.join("codex")).unwrap();
    let first = host.home.join("first");
    let second = host.home.join("second");
    for dir in [&first, &second] {
        std::fs::create_dir(dir).unwrap();
        write_fixture_executable(dir.join("node"), "runtime");
    }
    write_fixture_executable(second.join("npm"), "#!/usr/bin/env node\n");
    let host = cli::with_search_dirs(host, &[bin, first.clone(), second.clone()]).unwrap();
    assert_eq!(
        crate::launch::resolve(&host, target, None).unwrap().node,
        Some(first.join("node"))
    );
    let key = crate::plan_update(&host, target).target_key.unwrap();
    std::fs::rename(second.join("node"), second.join("old")).unwrap();
    write_fixture_executable(second.join("node"), "new");
    assert!(matches!(
        crate::planned_update::matching(&host, target, &key),
        Err(crate::Error::TargetChanged)
    ));
}

#[cfg(windows)]
#[test]
fn missing_npm_script_is_a_broken_launcher_but_a_custom_cmd_is_not() {
    let (_temp, host, target, _entry) = installation();
    let bin = host.home.join("node with 'quotes'");
    let shim = bin.join("codex.cmd");
    let host = cli::with_search_dirs(host, &[bin]).unwrap();
    std::fs::write(
        &shim,
        r#""%dp0%\node.exe" "%dp0%\node_modules\@openai\codex\gone.js" %*"#,
    )
    .unwrap();
    assert_eq!(
        crate::launch::resolve(&host, target, None).unwrap().problem,
        Some(crate::LaunchProblem::BrokenLauncher)
    );
    let error = crate::inspect(&host, target).unwrap_err();
    assert!(matches!(error.root(), crate::Error::BrokenLauncher { .. }));
    assert_eq!(
        error.response().launch_problem,
        Some(crate::LaunchProblem::BrokenLauncher)
    );
    assert_eq!(
        crate::auth_status(&host, target)
            .unwrap_err()
            .response()
            .launch_problem,
        Some(crate::LaunchProblem::BrokenLauncher)
    );
    assert!(error.to_string().contains("codex.cmd"));
    assert!(error.to_string().contains("gone.js"));
    std::fs::write(
        &shim,
        r#""%~dp0\node_modules\@openai\codex\bin\codex.js" %*"#,
    )
    .unwrap();
    let node = shim.with_file_name("node.exe");
    write_fixture_executable(&node, "node");
    let facts = crate::launch::resolve(&host, target, None).unwrap();
    assert_eq!(facts.problem, None);
    assert_eq!(facts.node, Some(node));
    assert_eq!(facts.method, None);
    std::fs::write(shim, "@echo off").unwrap();
    assert_eq!(
        crate::launch::resolve(&host, target, None).unwrap().problem,
        None
    );
}
