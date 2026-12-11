use super::*;

fn link_directory(target: &Path, link: &Path) {
    #[cfg(unix)]
    std::os::unix::fs::symlink(target, link).unwrap();
    #[cfg(windows)]
    {
        // mklink parses forward slashes as switches even inside a path argument.
        let link: PathBuf = link.components().collect();
        let target: PathBuf = target.components().collect();
        let output = std::process::Command::new("cmd.exe")
            .args(["/C", "mklink", "/J"])
            .arg(&link)
            .arg(&target)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "mklink {link:?} {target:?}: {output:?}"
        );
    }
}

fn setup(
    packaged: bool,
    moved: bool,
) -> (
    tempfile::TempDir,
    HostEnv,
    Target<'static>,
    PathBuf,
    PathBuf,
) {
    let temp = tempfile::tempdir().unwrap();
    let mut host = HostEnv {
        home: temp.path().into(),
        vars: Default::default(),
    };
    let home = host.home.join(if moved {
        "agent home with 'quotes'"
    } else {
        ".codex"
    });
    if moved {
        host.vars.insert(
            "CODEX_HOME".into(),
            home.to_string_lossy().into_owned().into(),
        );
    }
    let root = home.join("packages/standalone");
    let release = root.join("releases/0.169.0-test-target");
    let bin = if packaged {
        release.join("bin")
    } else {
        release.clone()
    };
    std::fs::create_dir_all(&bin).unwrap();
    let name = crate::cli::executable_name("codex");
    write_fixture_executable(bin.join(&name), "test executable");
    link_directory(&release, &root.join("current"));
    let launcher_bin = if moved {
        let path = host.home.join("custom tools");
        host.vars.insert(
            "CODEX_INSTALL_DIR".into(),
            path.to_string_lossy().into_owned().into(),
        );
        path
    } else if cfg!(windows) {
        let local = host.home.join("AppData/Local");
        host.vars.insert(
            "LOCALAPPDATA".into(),
            local.to_string_lossy().into_owned().into(),
        );
        local.join("Programs/OpenAI/Codex/bin")
    } else {
        host.home.join(".local/bin")
    };
    std::fs::create_dir_all(launcher_bin.parent().unwrap()).unwrap();
    let current_bin = if packaged {
        root.join("current/bin")
    } else {
        root.join("current")
    };
    #[cfg(windows)]
    link_directory(&current_bin, &launcher_bin);
    #[cfg(unix)]
    {
        std::fs::create_dir_all(&launcher_bin).unwrap();
        std::os::unix::fs::symlink(current_bin.join(&name), launcher_bin.join(&name)).unwrap();
    }
    host.vars.insert(
        "PATH".into(),
        launcher_bin.to_string_lossy().into_owned().into(),
    );
    let adapter = crate::providers::CODEX;
    (temp, host, adapter, launcher_bin.join(name), root)
}

#[test]
fn standalone_package_updates_through_the_moving_launcher() {
    for packaged in [false, true] {
        for moved in [false, true] {
            let (_temp, host, adapter, launcher, _root) = setup(packaged, moved);
            let found = discover(&host, &adapter);
            assert!(
                found.plan.automatic,
                "managed standalone installation: packaged={packaged}, moved={moved}"
            );
            assert_eq!(found.program, Some(launcher));
            assert_eq!(found.args, ["update"]);
            assert_eq!(found.plan.commands[0].method, CliUpdateMethod::Native);
            if moved {
                assert!(found.plan.commands[0].command.contains("CODEX_HOME="));
                assert!(
                    found.plan.commands[0]
                        .command
                        .contains("CODEX_INSTALL_DIR=")
                );
                assert!(found.plan.commands[0].command.contains(if cfg!(windows) {
                    "''quotes''"
                } else {
                    "'\\''quotes'\\''"
                }));
            }
        }
    }
}

#[test]
fn standalone_rejects_pinned_executables_and_explicit_overrides() {
    let (_temp, mut host, adapter, launcher, root) = setup(true, false);
    let pinned = root.join("releases/0.169.0-test-target/bin");
    host.vars
        .insert("PATH".into(), pinned.to_string_lossy().into_owned().into());
    assert!(!discover(&host, &adapter).plan.automatic);
    host.vars.insert(
        "AGENT_CLI_CODEX_PATH".into(),
        launcher.to_string_lossy().into_owned().into(),
    );
    assert_eq!(
        discover(&host, &adapter).plan.reason,
        Some(CliUpdateReason::CustomPath)
    );
}

#[test]
fn standalone_rejects_current_selections_outside_the_managed_release_tree() {
    let (_temp, host, adapter, _launcher, root) = setup(true, false);
    #[cfg(unix)]
    std::fs::remove_file(root.join("current")).unwrap();
    #[cfg(windows)]
    std::fs::remove_dir(root.join("current")).unwrap();
    let outside = host.home.join("unmanaged");
    std::fs::create_dir_all(outside.join("bin")).unwrap();
    write_fixture_executable(
        outside
            .join("bin")
            .join(crate::cli::executable_name("codex")),
        "test executable",
    );
    link_directory(&outside, &root.join("current"));
    assert!(!discover(&host, &adapter).plan.automatic);
}

#[test]
fn standalone_ignores_inherited_package_manager_hints_and_preserves_manual_environment() {
    let (_temp, mut host, adapter, _launcher, _root) = setup(true, true);
    host.vars.insert("CODEX_MANAGED_BY_NPM".into(), "1".into());
    let found = discover(&host, &adapter);
    assert!(found.plan.automatic);
    assert!(
        found
            .remove_env
            .contains(&"CODEX_MANAGED_BY_NPM".to_owned())
    );
    let command = &found.plan.commands[0].command;
    assert!(command.contains(if cfg!(windows) {
        "Remove-Item Env:CODEX_MANAGED_BY_NPM"
    } else {
        "-u CODEX_MANAGED_BY_NPM"
    }));
}

#[test]
fn standalone_launcher_directory_aliases_are_distinct_from_pinned_release_aliases() {
    let (_temp, mut host, adapter, launcher, root) = setup(true, false);
    let alias = host.home.join("launcher alias");
    link_directory(launcher.parent().unwrap(), &alias);
    host.vars
        .insert("PATH".into(), alias.to_string_lossy().into_owned().into());
    assert!(discover(&host, &adapter).plan.automatic);
    let pinned = host.home.join("pinned release alias");
    link_directory(&root.join("releases/0.169.0-test-target/bin"), &pinned);
    host.vars
        .insert("PATH".into(), pinned.to_string_lossy().into_owned().into());
    assert!(!discover(&host, &adapter).plan.automatic);
}

#[cfg(unix)]
#[test]
fn standalone_accepts_the_real_target_of_a_stable_launcher_directory_symlink() {
    let (_temp, mut host, adapter, launcher, _root) = setup(true, false);
    let declared_bin = launcher.parent().unwrap();
    let real_bin = host.home.join("dotfiles/bin");
    std::fs::create_dir_all(real_bin.parent().unwrap()).unwrap();
    std::fs::rename(declared_bin, &real_bin).unwrap();
    link_directory(&real_bin, declared_bin);
    host.vars.insert(
        "PATH".into(),
        real_bin.to_string_lossy().into_owned().into(),
    );
    assert!(discover(&host, &adapter).plan.automatic);
}

#[test]
fn missing_path_falls_back_to_the_installer_directory_and_respects_overrides() {
    let (_temp, mut host, adapter, launcher, _root) = setup(true, true);
    // Use explicit search directories so real system CLIs cannot influence this resolver test.
    let target = adapter;
    assert_eq!(
        cli::find_installed(&host, &[], &target.cli, target.recipe),
        Some(launcher)
    );
    host.vars.insert(
        target.cli.override_variable.into(),
        host.home.join("missing").display().to_string().into(),
    );
    assert_eq!(
        cli::find_installed(&host, &[], &target.cli, target.recipe),
        None
    );
}

#[test]
fn replacing_the_release_file_under_the_same_launcher_invalidates_its_plan() {
    let (_temp, host, adapter, launcher, _root) = setup(true, true);
    let target = adapter;
    let key = crate::plan_update(&host, target)
        .target_key
        .expect("automatic target");
    let selected = launcher.canonicalize().unwrap();
    let old = selected.with_extension("original");
    std::fs::rename(&selected, &old).unwrap();
    std::fs::copy(&old, &selected).unwrap();
    assert!(matches!(
        crate::planned_update::matching(&host, target, &key),
        Err(crate::Error::TargetChanged)
    ));
    assert!(crate::plan_update(&host, target).target_key.is_some());
}

#[test]
fn a_pre_epoch_release_timestamp_can_still_be_bound() {
    let (_temp, host, adapter, launcher, _root) = setup(true, true);
    let before_epoch = std::time::UNIX_EPOCH - std::time::Duration::from_secs(10);
    std::fs::File::options()
        .write(true)
        .open(launcher)
        .unwrap()
        .set_modified(before_epoch)
        .unwrap();
    let target = adapter;
    let key = crate::plan_update(&host, target).target_key.unwrap();
    assert!(crate::planned_update::matching(&host, target, &key).is_ok());
}

#[test]
fn a_validated_native_command_keeps_its_release_when_the_launcher_moves() {
    let (_temp, host, adapter, launcher, root) = setup(true, true);
    let original = launcher.canonicalize().unwrap();
    let target = adapter;
    let key = crate::plan_update(&host, target).target_key.unwrap();
    let validated = crate::planned_update::matching(&host, target, &key).unwrap();

    let next = root.join("releases/next");
    std::fs::create_dir_all(next.join("bin")).unwrap();
    std::fs::copy(
        &original,
        next.join("bin").join(original.file_name().unwrap()),
    )
    .unwrap();
    #[cfg(unix)]
    std::fs::remove_file(root.join("current")).unwrap();
    #[cfg(windows)]
    std::fs::remove_dir(root.join("current")).unwrap();
    link_directory(&next, &root.join("current"));
    assert_ne!(launcher.canonicalize().unwrap(), original);
    assert_eq!(validated.program.unwrap().canonicalize().unwrap(), original);
}
