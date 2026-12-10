//! SHA-256 of the bootstrap bytes behind Anthropic's official install.sh and install.ps1 links.
//! The upstream bootstrap verifies the platform payload against the official release manifest.
use crate::recipe::{CliFirstInstall, InstallerKind};

pub(super) const RECIPE: Option<CliFirstInstall> =
    if cfg!(all(target_os = "macos", target_arch = "aarch64"))
        || cfg!(all(windows, target_arch = "x86_64"))
    {
        Some(CliFirstInstall {
            publisher: "Anthropic",
            url: if cfg!(windows) {
                "https://downloads.claude.ai/claude-code-releases/bootstrap.ps1"
            } else {
                "https://downloads.claude.ai/claude-code-releases/bootstrap.sh"
            },
            sha256: if cfg!(windows) {
                "cd17c6b555f761d60373659824bf805e1510538226e4c7028e19d7494937a333"
            } else {
                "2c5506d110560bf618bbe88f678f2c2a0047c86a9c6585fc84976120b1de0b44"
            },
            kind: if cfg!(windows) {
                InstallerKind::PowerShell
            } else {
                InstallerKind::Bash
            },
            unsupported_home_chars: if cfg!(windows) { &['[', ']', '`'] } else { &[] },
            args: &[],
            env: &[],
            remove_env: &["BASH_ENV", "ENV"],
        })
    } else {
        None
    };
