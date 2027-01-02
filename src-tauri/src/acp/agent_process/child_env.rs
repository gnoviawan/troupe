//! What an agent child must not inherit: the server's own secrets, and the
//! Claude credentials its launch gate strips.

use std::collections::HashMap;
use std::process::Command;

use agent_client_protocol::v1::schema::EnvVariable;

use crate::acp::claude_agent::{StripScope, CLAUDE_API_KEY_LAUNCH, STRIP_CLAUDE_CREDENTIALS};

/// Whether `name` holds a secret of the Troupe server itself, such as
/// `TROUPE_WEB_AUTH_TOKEN`. An agent that read it could control the server.
pub(crate) fn is_server_secret(name: &str) -> bool {
    const SECRET_WORDS: &[&str] = &[
        "TOKEN",
        "SECRET",
        "PASSWORD",
        "PASSPHRASE",
        "CREDENTIAL",
        "CREDENTIALS",
        "NONCE",
    ];
    let name = name.to_ascii_uppercase();
    let Some(suffix) = [crate::brand_env::PREFIX, crate::brand_env::LEGACY_PREFIX]
        .iter()
        .find_map(|prefix| name.strip_prefix(prefix))
    else {
        return false;
    };
    // `TROUPE_TOKEN` is the Troupe MCP token a user gives an agent on purpose.
    if suffix.starts_with("STRIP_") || suffix == "TOKEN" {
        return false;
    }
    suffix.ends_with("API_KEY")
        || suffix.ends_with("PRIVATE_KEY")
        || suffix.split('_').any(|word| SECRET_WORDS.contains(&word))
}

/// Remove every server secret from `command`, inherited or set on it.
pub(crate) fn remove_server_secrets(command: &mut Command) {
    let set = command
        .get_envs()
        .filter_map(|(name, _)| name.to_str().map(str::to_string));
    let inherited = std::env::vars_os().filter_map(|(name, _)| name.into_string().ok());
    let secrets: Vec<String> = set
        .chain(inherited)
        .filter(|name| is_server_secret(name))
        .collect();
    for name in secrets {
        command.env_remove(name);
    }
    // Named outright, so they go even when this process spells them otherwise.
    for name in crate::brand_env::names("WEB_AUTH_TOKEN") {
        command.env_remove(name);
    }
}

/// The host environment without server secrets, for expanding references: a
/// client value `$TROUPE_WEB_AUTH_TOKEN` must not carry the token out.
pub(super) fn expansion_base() -> HashMap<String, String> {
    let mut base = crate::acp::claude_agent::process_env();
    base.retain(|name, _| !is_server_secret(name));
    base
}

fn claude_scope(env: &[EnvVariable]) -> Option<StripScope> {
    env.iter()
        .find(|var| var.name == STRIP_CLAUDE_CREDENTIALS)
        .and_then(|var| StripScope::from_marker(&var.value))
}

/// Whether the entry `name` stays out of the child.
pub(super) fn withheld(env: &[EnvVariable], name: &str) -> bool {
    name == STRIP_CLAUDE_CREDENTIALS
        || name == CLAUDE_API_KEY_LAUNCH
        || is_server_secret(name)
        || claude_scope(env).is_some_and(|scope| scope.strips(name))
}

/// Remove what the child would otherwise inherit. Runs after its entries.
pub(super) fn scrub(command: &mut Command, env: &[EnvVariable]) {
    if let Some(scope) = claude_scope(env) {
        for name in scope.names() {
            command.env_remove(name);
        }
    }
    remove_server_secrets(command);
}

#[cfg(test)]
#[path = "child_env_tests.rs"]
mod tests;
