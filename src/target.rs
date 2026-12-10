//! Provider installation metadata independent of the calling application.
use crate::{cli::AgentCli, recipe::CliUpdate};

#[derive(Clone, Copy)]
pub struct Target<'a> {
    pub name: &'a str,
    pub cli: AgentCli,
    pub config_variable: &'static str,
    /// The configuration directory in the user's home when `config_variable` is not set.
    pub default_config_directory: &'static str,
    pub recipe: Option<CliUpdate>,
}
