use super::*;

fn setup() -> (tempfile::TempDir, HostEnv, Target<'static>) {
    let temp = tempfile::tempdir().unwrap();
    let host = HostEnv {
        home: temp.path().into(),
        vars: Default::default(),
    };
    let adapter = crate::providers::CLAUDE_CODE;
    (temp, host, adapter)
}

#[test]
fn native_installation_uses_its_managed_launcher_and_own_update_command() {
    let (_temp, host, adapter) = setup();
    let recipe = adapter.recipe.unwrap().native.unwrap();
    let launcher = host.home.join(recipe.launcher);
    let version = host.home.join(recipe.versions).join("2.1.89");
    std::fs::create_dir_all(launcher.parent().unwrap()).unwrap();
    std::fs::create_dir_all(version.parent().unwrap()).unwrap();
    write_fixture_executable(&version, "test CLI");
    #[cfg(unix)]
    std::os::unix::fs::symlink(&version, &launcher).unwrap();
    #[cfg(windows)]
    std::fs::copy(&version, &launcher).unwrap();
    let found = discover(&host, &adapter);
    assert!(found.plan.automatic);
    assert_eq!(found.program, Some(launcher));
    assert_eq!(found.args, ["update"]);
    assert_eq!(found.plan.commands[0].method, CliUpdateMethod::Native);
}

#[cfg(target_os = "macos")]
#[test]
fn homebrew_preserves_the_selected_stable_or_latest_cask() {
    let (_temp, host, adapter) = setup();
    let recipe = adapter.recipe.unwrap();
    for cask in ["claude-code", "claude-code@latest"] {
        let binary = host.home.join("Caskroom").join(cask).join("2.1.89/claude");
        let launcher = host.home.join("bin/claude");
        let (_, args, _) = brew(&launcher, &binary, "claude", recipe).unwrap();
        assert!(brew(&binary, &binary, "claude", recipe).is_none());
        assert_eq!(args, ["upgrade", "--cask", cask]);
    }
}

#[cfg(unix)]
#[test]
fn brew_aliases_must_pass_through_the_moving_launcher() {
    use std::os::unix::fs::symlink;
    let temp = tempfile::tempdir().unwrap();
    let prefix = temp.path().canonicalize().unwrap();
    let bin = prefix.join("bin");
    let aliases = prefix.join("aliases");
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::create_dir_all(&aliases).unwrap();
    let release = prefix.join("releases/old");
    std::fs::create_dir_all(&release).unwrap();
    let pinned = release.join("cli");
    write_fixture_executable(&pinned, "baseline");
    let launcher = bin.join("claude");
    symlink(&pinned, &launcher).unwrap();
    let selected = aliases.join("claude");
    symlink("next-link", &selected).unwrap();
    symlink("../bin/claude", aliases.join("next-link")).unwrap();
    assert!(brew_launcher::follows(&selected, &launcher, &release).is_some());
    let alternate_case = bin.join("Claude");
    if alternate_case.exists() {
        assert!(brew_launcher::follows(&alternate_case, &launcher, &release).is_some());
    } else {
        symlink(&pinned, &alternate_case).unwrap();
        assert!(brew_launcher::follows(&alternate_case, &launcher, &release).is_none());
    }
    // Both aliases reach the moving launcher today but break once brew removes the release.
    let detour = aliases.join("detour");
    symlink(release.join("../../bin/claude"), &detour).unwrap();
    assert!(detour.is_file());
    assert!(brew_launcher::follows(&detour, &launcher, &release).is_none());
    let via_directory = aliases.join("via-dir");
    symlink(release.join("../../bin"), &via_directory).unwrap();
    assert!(brew_launcher::follows(&via_directory.join("claude"), &launcher, &release).is_none());
    let direct = aliases.join("pinned");
    symlink(&pinned, &direct).unwrap();
    assert!(brew_launcher::follows(&direct, &launcher, &release).is_none());
}

#[cfg(unix)]
#[test]
fn npm_native_optional_dependency_is_identified_through_the_packages_bin_entry() {
    for arch in ["arm64", "x64"] {
        let (_temp, mut host, adapter) = setup();
        let prefix = host.home.join("node");
        let package = prefix.join("lib/node_modules/@anthropic-ai/claude-code");
        let optional = prefix.join(format!(
            "lib/node_modules/@anthropic-ai/claude-code-darwin-{arch}"
        ));
        std::fs::create_dir_all(&package).unwrap();
        std::fs::create_dir_all(&optional).unwrap();
        std::fs::create_dir_all(prefix.join("bin")).unwrap();
        std::fs::write(
            package.join("package.json"),
            r#"{"name":"@anthropic-ai/claude-code","bin":{"claude":"claude"}}"#,
        )
        .unwrap();
        write_fixture_executable(optional.join("claude"), "test CLI");
        std::os::unix::fs::symlink(optional.join("claude"), package.join("claude")).unwrap();
        std::os::unix::fs::symlink(package.join("claude"), prefix.join("bin/claude")).unwrap();
        write_fixture_executable(prefix.join("bin/npm"), "test npm");
        host.vars.insert(
            "PATH".into(),
            prefix.join("bin").to_string_lossy().into_owned().into(),
        );
        let found = discover(&host, &adapter);
        assert!(found.plan.automatic);
        assert_eq!(found.plan.commands[0].method, CliUpdateMethod::Npm);
        assert_eq!(found.args[3], prefix.to_string_lossy());
        assert_eq!(found.args[4], "@anthropic-ai/claude-code@latest");
    }
}

#[test]
fn winget_recognizes_only_the_actual_package_store_and_preserves_scope() {
    let (_temp, mut host, adapter) = setup();
    let recipe = adapter.recipe.unwrap();
    let local = host.home.join("AppData/Local");
    let machine = host.home.join("Program Files");
    host.vars.insert(
        "PROGRAMFILES".into(),
        machine.to_string_lossy().into_owned().into(),
    );
    for (base, scope) in [(local.join("Microsoft"), "user"), (machine, "machine")] {
        let package =
            base.join("WinGet/Packages/Anthropic.ClaudeCode_Microsoft.Winget.Source_8wekyb3d8bbwe");
        std::fs::create_dir_all(&package).unwrap();
        let (_, args, method) = winget(&host, &package.join("claude.exe"), recipe).unwrap();
        assert_eq!(method, CliUpdateMethod::Winget);
        assert_eq!(args[2], "Anthropic.ClaudeCode");
        assert!(args.windows(2).any(|pair| pair == ["--scope", scope]));
        assert!(args.contains(&"--disable-interactivity".into()));
    }
    let foreign =
        local.join("Microsoft/WinGet/Packages/Anthropic.ClaudeCode_Microsoft.Winget.Source_other");
    std::fs::create_dir_all(&foreign).unwrap();
    assert!(winget(&host, &foreign.join("claude.exe"), recipe).is_none());
    let unrelated = host
        .home
        .join("other/Anthropic.ClaudeCode_Microsoft.Winget.Source_8wekyb3d8bbwe");
    std::fs::create_dir_all(&unrelated).unwrap();
    assert!(winget(&host, &unrelated.join("claude.exe"), recipe).is_none());
}
