//! Environment variables that can sign Codex in as someone other than the
//! login stored in `CODEX_HOME`. Every place that runs Codex for a managed
//! Account removes this one list.

use std::collections::HashMap;

/// The names Codex (`codex-rs/login/src/auth/manager.rs`,
/// `codex-rs/protocol/src/shell_environment.rs`) and codex-acp read for
/// authentication. The workload identity names go together: Codex refuses to
/// check a login when only some of them are set.
pub(crate) const STRIPPED_CREDENTIALS: &[&str] = &[
    "OPENAI_API_KEY",
    "CODEX_ACCESS_TOKEN",
    "CODEX_API_KEY",
    "DEFAULT_AUTH_REQUEST",
    "OPENAI_FEDERATION_RULE_ID",
    "OPENAI_IDENTITY_TOKEN_FILE",
    "OPENAI_IDENTITY_TOKEN_SOURCE",
    "OPENAI_SPIFFE_AUDIENCE",
    "OPENAI_SPIFFE_ID",
    "OPENAI_WORKLOAD_IDENTITY_CONTEXT",
];

/// Whether `name` is one of [`STRIPPED_CREDENTIALS`]. Windows environment
/// names ignore case.
pub(crate) fn is_credential(name: &str) -> bool {
    STRIPPED_CREDENTIALS.iter().any(|known| {
        if cfg!(windows) {
            known.eq_ignore_ascii_case(name)
        } else {
            *known == name
        }
    })
}

/// Remove every credential from an agent env.
pub(super) fn strip_env(env: &mut HashMap<String, String>) {
    env.retain(|name, _| !is_credential(name));
}

/// Remove every credential from a child, including inherited values.
pub(crate) fn strip_command(command: &mut std::process::Command) {
    for name in STRIPPED_CREDENTIALS {
        command.env_remove(name);
    }
}

#[cfg(test)]
#[path = "credentials_tests.rs"]
mod tests;
