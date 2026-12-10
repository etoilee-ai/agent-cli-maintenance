//! Installer trust anchors are reviewed alongside adapter compatibility pins; see docs/design.md.
use crate::recipe::{CliFirstInstall, InstallerKind};

pub(super) const RECIPE: Option<CliFirstInstall> = if cfg!(all(
    target_os = "macos",
    target_arch = "aarch64"
)) || cfg!(all(
    windows,
    target_arch = "x86_64"
)) {
    Some(CliFirstInstall {
        publisher: "OpenAI",
        url: if cfg!(windows) {
            "https://raw.githubusercontent.com/openai/codex/rust-v0.174.0/scripts/install/install.ps1"
        } else {
            "https://raw.githubusercontent.com/openai/codex/rust-v0.174.0/scripts/install/install.sh"
        },
        sha256: if cfg!(windows) {
            "9c7ec5ecb7c90718808d3ab1fc8b285f51f8c28f90c1505aadf333f96645c706"
        } else {
            "58a00f6540fe1abc76766e329ae799172836af75c1766e30e9dcc6c22f20ba99"
        },
        kind: if cfg!(windows) {
            InstallerKind::PowerShell
        } else {
            InstallerKind::Shell
        },
        unsupported_home_chars: &[],
        args: if cfg!(windows) {
            &["latest"]
        } else {
            &["--release", "latest"]
        },
        env: &[("CODEX_NON_INTERACTIVE", "1")],
        remove_env: &[
            "CODEX_INSTALL_DAEMON_ONLY",
            "CODEX_INSTALL_DEFER_SELECTION",
            "CODEX_INSTALL_IF_LATEST",
            "CODEX_INSTALL_IF_CURRENT",
            "CODEX_UPDATE_FROM_RELEASE",
            "CODEX_MANAGED_BY_NPM",
            "CODEX_MANAGED_BY_BUN",
            "CODEX_MANAGED_BY_PNPM",
            "CODEX_MANAGED_BY_VITE_PLUS",
        ],
    })
} else {
    None
};
