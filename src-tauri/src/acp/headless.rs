//! What a headless session needs from its agent before the list of allowed
//! tools says anything. The host answers from that list, so it holds only for
//! an agent that asks about each tool, and names the right kind of tool when it
//! asks. How much a crew member asks is another question
//! ([`super::approval_reach`]): there a person reads each request.
//!
//! [`rule`] is the one place that says what an agent may do headless.

use agent_client_protocol::schema::v1::ToolKind;

use super::approval_reach::registry_id;
use super::session::ToolAllowlist;

/// How a session runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Rule {
    /// In a mode that asks about everything. With `has_to_act` a mode in which
    /// the agent only answers will not do.
    Asks { has_to_act: bool },
    /// In the mode the agent starts in, which asks about nothing: whoever
    /// allowed `execute` allowed everything a command can do.
    Unasked,
}

/// The rule for a session of the agent `config_id` that may use `tools`, or
/// why it does not run.
pub(crate) fn rule(config_id: Option<&str>, tools: &ToolAllowlist) -> Result<Rule, &'static str> {
    let any = |kinds: &[ToolKind]| kinds.iter().any(|kind| tools.allows(*kind));
    match registry_id(config_id.unwrap_or_default()) {
        // Its sub-agents ask about nothing. It asks before it starts one, but
        // as `think`, or as `other` for one the user configured.
        "cline" if any(&[ToolKind::Other, ToolKind::Think]) => Err(
            "Cline's sub-agents run every tool without asking, and a step that allows other tools lets it start them; turn off other tools for this step, or use another agent",
        ),
        // Every request is `other`, for a command too, and what the user always
        // allowed in any Goose chat is not asked about.
        "goose" => Err(
            "Goose does not say which kind of tool it asks about, and skips the question for tools that were always allowed in an earlier chat; use another agent",
        ),
        "opencode" if any(&[ToolKind::Execute]) => Ok(Rule::Unasked),
        "opencode" => Err(
            "OpenCode runs commands without asking in every mode, so it runs only in a step that allows running commands (full access); allow that, or use another agent",
        ),
        _ => Ok(Rule::Asks {
            has_to_act: any(&[
                ToolKind::Edit,
                ToolKind::Delete,
                ToolKind::Move,
                ToolKind::Execute,
            ]),
        }),
    }
}

#[cfg(test)]
#[path = "headless_tests.rs"]
mod tests;
