//! The environment of an agent process.

use std::collections::HashMap;

use super::child_env;

/// Apply ACP stdio env entries. When the Codex account gate set
/// [`STRIP_CODEX_API_CREDENTIALS`](crate::acp::codex_agent::STRIP_CODEX_API_CREDENTIALS),
/// also drop that marker and the Codex credential names from the child,
/// including values inherited from this process. The Antigravity account gate
/// does the same with
/// [`STRIP_ANTIGRAVITY_API_CREDENTIALS`](crate::acp::antigravity_agent::STRIP_ANTIGRAVITY_API_CREDENTIALS)
/// for `GEMINI_API_KEY` and `GOOGLE_API_KEY`. The host environment is left
/// unchanged.
pub(crate) fn apply_stdio_env(
    command: &mut std::process::Command,
    env: &[agent_client_protocol::v1::schema::EnvVariable],
) {
    let marked = |marker: &str| env.iter().any(|var| var.name == marker && var.value == "1");
    let codex_marker = crate::acp::codex_agent::STRIP_CODEX_API_CREDENTIALS;
    let antigravity_marker = crate::acp::antigravity_agent::STRIP_ANTIGRAVITY_API_CREDENTIALS;
    let strip_codex = marked(codex_marker);
    let strip_antigravity = marked(antigravity_marker);
    // Project env values arrive unexpanded from the renderer (it has no
    // process env): expand `$VAR`/`${VAR}`/`%VAR%` against the host process
    // env, the same expansion the PTY spawn path applies in
    // `merge_environment`, so an ACP agent does not receive a literal `$HOME`.
    let expand = expander();
    for env_var in env {
        if child_env::withheld(env, &env_var.name) {
            continue;
        }
        if strip_codex && is_stripped_codex_credential(&env_var.name) {
            continue;
        }
        if strip_antigravity && is_stripped_antigravity_credential(&env_var.name) {
            continue;
        }
        command.env(&env_var.name, expand(&env_var.value));
    }
    if strip_codex {
        command.env_remove(codex_marker);
        crate::acp::codex_agent::credentials::strip_command(command);
    }
    if strip_antigravity {
        command.env_remove(antigravity_marker);
        for name in crate::acp::antigravity_agent::STRIPPED_CREDENTIALS {
            command.env_remove(name);
        }
    }
    child_env::scrub(command, env);
}

/// Fills in the variables of an env value from this process's environment.
/// Non-Unicode entries are skipped: they cannot be named by a reference.
pub(crate) fn expander() -> impl Fn(&str) -> String {
    let base: HashMap<String, String> = child_env::expansion_base();
    move |value| {
        crate::pty::env_expand::expand_env_references(value, &base, cfg!(target_os = "windows"))
    }
}

fn is_stripped_codex_credential(name: &str) -> bool {
    crate::acp::codex_agent::credentials::is_credential(name)
        || name == crate::acp::codex_agent::STRIP_CODEX_API_CREDENTIALS
}

fn is_stripped_antigravity_credential(name: &str) -> bool {
    crate::acp::antigravity_agent::STRIPPED_CREDENTIALS.contains(&name)
        || name == crate::acp::antigravity_agent::STRIP_ANTIGRAVITY_API_CREDENTIALS
}
