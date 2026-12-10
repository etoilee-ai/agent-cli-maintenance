use std::{
    path::{Path, PathBuf},
    process::Command,
    sync::OnceLock,
};

/// A native, dependency-free provider fixture runs on both supported operating systems.
/// Unlike copying a protected system shell, rustc's output can be executed from a temp directory.
pub fn fixture_binary() -> &'static Path {
    static BUILT: OnceLock<tempfile::TempDir> = OnceLock::new();
    let directory = BUILT.get_or_init(|| {
        let directory = tempfile::tempdir().unwrap();
        let output = Command::new(std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into()))
            .args(["--edition=2024", "--crate-name", "maintenance_fixture"])
            .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/cli.rs"))
            .arg("-o")
            .arg(binary_path(directory.path()))
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        directory
    });
    // Keep the directory alive for every test using the executable.
    static PATH: OnceLock<PathBuf> = OnceLock::new();
    PATH.get_or_init(|| binary_path(directory.path())).as_path()
}

fn binary_path(directory: &Path) -> PathBuf {
    directory.join(if cfg!(windows) {
        "fixture.exe"
    } else {
        "fixture"
    })
}
