use crate::{Target, cli::AgentCli, recipe::*};
mod codex;

// The npm distribution and official first installers cover the same targets.
// Both reviewed macOS bootstraps select the native payload at runtime, including
// when launched by a translated process on Apple silicon.
pub(crate) const SUPPORTED_TARGET: bool = cfg!(any(
    all(
        target_os = "macos",
        any(target_arch = "aarch64", target_arch = "x86_64")
    ),
    all(windows, target_arch = "x86_64"),
));

pub const CODEX: Target<'static> = Target {
    name: "Codex",
    cli: AgentCli {
        program: "codex",
        override_variable: "AGENT_CLI_CODEX_PATH",
        cmd_shim: true,
        native_npm_package: None,
    },
    config_variable: "CODEX_HOME",
    default_config_directory: ".codex",
    recipe: Some(CliUpdate {
        authentication: CliAuth {
            status_args: &["login", "status"],
            login_args: &["login"],
            status_format: AuthStatusFormat::SignedOutLine("Not logged in"),
            manual: "codex login",
        },
        first_install: codex::RECIPE,
        npm_package: "@openai/codex",
        npm_platform_binaries: &[
            (
                "@openai/codex-darwin-x64",
                "vendor/x86_64-apple-darwin/bin/codex",
            ),
            (
                "@openai/codex-darwin-arm64",
                "vendor/aarch64-apple-darwin/bin/codex",
            ),
            (
                "@openai/codex-win32-x64",
                "vendor/x86_64-pc-windows-msvc/bin/codex.exe",
            ),
            (
                "@openai/codex-win32-arm64",
                "vendor/aarch64-pc-windows-msvc/bin/codex.exe",
            ),
            (
                "@openai/codex-linux-x64",
                "vendor/x86_64-unknown-linux-musl/bin/codex",
            ),
            (
                "@openai/codex-linux-arm64",
                "vendor/aarch64-unknown-linux-musl/bin/codex",
            ),
        ],
        brew_casks: &["codex"],
        native: None,
        standalone: Some(StandaloneCliUpdate {
            package_directory: "packages/standalone",
            launcher: if cfg!(windows) {
                "Programs/OpenAI/Codex/bin/codex.exe"
            } else {
                ".local/bin/codex"
            },
            launcher_root_variable: if cfg!(windows) {
                Some("LOCALAPPDATA")
            } else {
                None
            },
            install_dir_variable: "CODEX_INSTALL_DIR",
            args: &["update"],
            remove_env: &[
                "CODEX_MANAGED_BY_NPM",
                "CODEX_MANAGED_BY_BUN",
                "CODEX_MANAGED_BY_PNPM",
                "CODEX_MANAGED_BY_VITE_PLUS",
            ],
        }),
        winget_id: None,
        version: CliVersionFormat {
            prefix: "codex-cli ",
            suffix: "",
        },
    }),
};
mod claude_code;
pub const CLAUDE_CODE: Target<'static> = Target {
    name: "Claude Code",
    cli: AgentCli {
        program: "claude",
        override_variable: "AGENT_CLI_CLAUDE_PATH",
        cmd_shim: false,
        native_npm_package: Some("@anthropic-ai/claude-code"),
    },
    config_variable: "CLAUDE_CONFIG_DIR",
    default_config_directory: ".claude",
    recipe: Some(CliUpdate {
        authentication: CliAuth {
            status_args: &["auth", "status"],
            login_args: &["auth", "login"],
            status_format: AuthStatusFormat::JsonBoolean("loggedIn"),
            manual: "Open Claude Code in a terminal and run /login.",
        },
        first_install: claude_code::RECIPE,
        npm_package: "@anthropic-ai/claude-code",
        npm_platform_binaries: &[],
        brew_casks: &["claude-code", "claude-code@latest"],
        native: Some(NativeCliUpdate {
            launcher: if cfg!(windows) {
                ".local/bin/claude.exe"
            } else {
                ".local/bin/claude"
            },
            versions: ".local/share/claude/versions",
            args: &["update"],
        }),
        standalone: None,
        winget_id: Some("Anthropic.ClaudeCode"),
        version: CliVersionFormat {
            prefix: "",
            suffix: " (Claude Code)",
        },
    }),
};
pub fn get(id: &str) -> Option<Target<'static>> {
    match id {
        "codex" => Some(CODEX),
        "claude-code" => Some(CLAUDE_CODE),
        _ => None,
    }
}
