//! Emit the current OS's reviewed bootstrap metadata for isolated upstream compatibility tests.
use agent_cli_maintenance::{providers, recipe::InstallerKind};
use serde_json::json;

fn main() {
    let entries: Vec<_> = [
        ("codex", providers::CODEX),
        ("claude-code", providers::CLAUDE_CODE),
    ]
    .into_iter()
    .filter_map(|(id, target)| {
        let recipe = target.recipe?.first_install?;
        Some(json!({
            "id": id,
            "url": recipe.url,
            "sha256": recipe.sha256,
            "kind": match recipe.kind {
                InstallerKind::Shell => "shell",
                InstallerKind::Bash => "bash",
                InstallerKind::PowerShell => "powershell",
            },
            "env": recipe.env,
            "remove_env": recipe.remove_env,
        }))
    })
    .collect();
    println!("{}", json!({"installers": entries}));
}
