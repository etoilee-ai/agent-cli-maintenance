//! A standalone provider/interpreter fixture: compiled by tests, never shipped in the npm package.
use std::{
    env, fs,
    path::PathBuf,
    process::{self, Command},
    thread,
    time::Duration,
};

fn main() {
    let args: Vec<_> = env::args().skip(1).collect();
    #[cfg(unix)]
    if args.first().is_some_and(|arg| {
        PathBuf::from(arg)
            .file_name()
            .is_some_and(|name| name == "npm")
    }) {
        use std::os::unix::process::CommandExt;
        panic!(
            "fixture interpreter: {}",
            Command::new("/bin/sh").args(&args).exec()
        );
    }
    if args == ["--fixture-helper"] {
        thread::sleep(Duration::from_secs(30));
        return;
    }
    let home = PathBuf::from(env::var_os("HOME").expect("fixture HOME"));
    let mode = env::var("MAINTENANCE_FIXTURE_MODE").unwrap_or_default();
    let codex = env::var("MAINTENANCE_FIXTURE_AGENT").as_deref() == Ok("codex");
    let status = if codex {
        vec!["login", "status"]
    } else {
        vec!["auth", "status"]
    };
    let login = if codex {
        vec!["login"]
    } else {
        vec!["auth", "login"]
    };
    if args == ["--version"] {
        if mode == "invalid-version"
            || (mode == "invalid-final-version" && home.join("updated").exists())
        {
            println!("not a provider version");
            return;
        }
        if mode == "oversized-version" {
            println!("{}", "x".repeat(65537));
            return;
        }
        if mode == "hold-probe" {
            hold(&home);
        }
        if mode == "hold-final-probe" && home.join("updated").exists() {
            hold(&home);
        }
        if mode == "hold-second-probe" {
            let visited = home.join("probe-visited");
            if visited.exists() {
                hold(&home);
            }
            fs::write(visited, "ready").unwrap();
        }
        if mode == "environment" {
            assert!(env::var_os("MAINTENANCE_AMBIENT_SECRET").is_none());
            assert_eq!(
                home,
                PathBuf::from(env::var_os("MAINTENANCE_FIXTURE_HOME").unwrap())
            );
            assert_eq!(
                env::current_dir().unwrap().canonicalize().unwrap(),
                home.canonicalize().unwrap()
            );
            assert_eq!(
                env::var_os("USERPROFILE"),
                Some(home.clone().into_os_string())
            );
        }
        if let Some(payload) = env::var_os("MAINTENANCE_FIXTURE_PAYLOAD") {
            fs::write(payload, "changed during version probe").unwrap();
        }
        if codex {
            let version =
                env::var("MAINTENANCE_FIXTURE_VERSION").unwrap_or_else(|_| "0.174.0".into());
            println!("codex-cli {version}");
        } else if home.join("updated").exists() {
            println!("2.1.90 (Claude Code)");
        } else {
            println!("2.1.89 (Claude Code)");
        }
    } else if args == status {
        if mode == "hold-status" {
            hold(&home);
        }
        if mode == "unknown" {
            println!("private-marker");
            return;
        }
        let ready = home.join("authorized").exists();
        if codex {
            println!("{}", if ready { "Logged in" } else { "Not logged in" });
        } else {
            println!("{{\"loggedIn\":{ready},\"email\":\"private-marker\"}}");
        }
        if !ready {
            process::exit(1);
        }
    } else if args == login {
        if mode == "hold-login" {
            hold(&home);
        }
        if mode == "move-release" {
            let program = env::current_exe().unwrap();
            fs::rename(program.with_file_name("replacement"), program).unwrap();
            fs::write(home.join("authorized"), "ready").unwrap();
            return;
        }
        let mut log = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(home.join("logins"))
            .unwrap();
        use std::io::Write;
        writeln!(log, "attempt").unwrap();
        eprintln!("private-marker");
        if mode == "login-fails" {
            process::exit(1);
        }
        if mode == "no-credentials" {
            return;
        }
        if mode == "login-environment" {
            assert_eq!(
                env::current_dir().unwrap().canonicalize().unwrap(),
                home.canonicalize().unwrap()
            );
            assert_eq!(env::var_os("USERPROFILE").unwrap(), home.as_os_str());
            let dirs: Vec<_> = env::split_paths(&env::var_os("PATH").unwrap()).collect();
            assert_eq!(dirs[0], env::current_exe().unwrap().parent().unwrap());
            assert_eq!(dirs[1], home.join(".local/bin"));
            assert_eq!(dirs[2], home.join("shadow"));
            assert_eq!(dirs[3], home.join(".local/bin"));
            assert_eq!(dirs[4], home.join(".local/bin"));
            fs::write(home.join("env-ok"), "ok").unwrap();
        }
        fs::write(home.join("authorized"), "ready").unwrap();
    } else if args == ["update"] {
        if mode == "hold" {
            hold(&home);
        } else {
            fs::write(home.join("updated"), "ready").unwrap();
        }
    } else {
        process::exit(99);
    }
}

fn hold(home: &std::path::Path) {
    let mut helper = Command::new(env::current_exe().unwrap())
        .arg("--fixture-helper")
        .spawn()
        .unwrap();
    fs::write(home.join("helper-pid"), helper.id().to_string()).unwrap();
    fs::write(home.join("updater-pid"), process::id().to_string()).unwrap();
    fs::write(home.join("tree-ready"), "ready").unwrap();
    let _ = helper.wait();
}
