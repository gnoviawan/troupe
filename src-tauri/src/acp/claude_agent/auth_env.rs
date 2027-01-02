//! Environment variables that decide how Claude Code authenticates, and the
//! ones a managed Claude launch keeps from its agent.

use std::collections::HashMap;

use super::ANTHROPIC_API_KEY_ENV;

/// Set on a managed Claude launch in Claude Code mode. `apply_stdio_env`
/// drops it and the credentials its [`StripScope`] names, inherited ones too.
pub(crate) const STRIP_CLAUDE_CREDENTIALS: &str = "TERMUL_STRIP_CLAUDE_CREDENTIALS";

/// Set on a managed Claude launch in API-key mode: `node` is resolved on the
/// host's PATH. `apply_stdio_env` drops the marker.
pub(crate) const CLAUDE_API_KEY_LAUNCH: &str = "TERMUL_CLAUDE_API_KEY_LAUNCH";

pub(super) const CLAUDE_CODE_EXECUTABLE_ENV: &str = "CLAUDE_CODE_EXECUTABLE";

/// Tokens that win over the login stored for a config dir.
const TOKENS: &[&str] = &[
    "ANTHROPIC_AUTH_TOKEN",
    "CLAUDE_CODE_OAUTH_TOKEN",
    "CLAUDE_CODE_OAUTH_TOKEN_FILE_DESCRIPTOR",
    "CLAUDE_CODE_API_KEY_FILE_DESCRIPTOR",
    "CLAUDE_CODE_GATEWAY_TOKEN_FILE_DESCRIPTOR",
];

/// Switches that move Claude Code to a cloud provider.
const CLOUD_SWITCHES: &[&str] = &[
    "CLAUDE_CODE_USE_BEDROCK",
    "CLAUDE_CODE_USE_VERTEX",
    "CLAUDE_CODE_USE_FOUNDRY",
    "CLAUDE_CODE_USE_MANTLE",
    "CLAUDE_CODE_USE_ANTHROPIC_AWS",
    "CLAUDE_CODE_USE_ANTHROPIC_GOOGLE_CLOUD",
];

/// Other ways to name credentials outside the config dir. They drive auth
/// only together with further setup.
const OTHER_SOURCES: &[&str] = &[
    "CLAUDE_SECURESTORAGE_CONFIG_DIR",
    "CLAUDE_CODE_OAUTH_REFRESH_TOKEN",
    "CLAUDE_CODE_HOST_CREDS_FILE",
    "CLAUDE_CODE_HOST_AUTH_ENV_VAR",
    "CLAUDE_CODE_USE_GATEWAY",
    "ANTHROPIC_PROFILE",
    "ANTHROPIC_CONFIG_DIR",
    "ANTHROPIC_FEDERATION_RULE_ID",
    "ANTHROPIC_IDENTITY_TOKEN",
    "ANTHROPIC_IDENTITY_TOKEN_FILE",
];

/// Which credentials a Claude Code mode launch or probe goes without.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StripScope {
    /// The host's own profile, or one the project env names: only the API key,
    /// which belongs to API-key mode.
    Default,
    /// A linked Account: everything that would override its own login.
    Linked,
}

impl StripScope {
    pub(super) fn of_dir(linked: bool) -> Self {
        if linked {
            Self::Linked
        } else {
            Self::Default
        }
    }

    pub(super) fn marker(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::Linked => "linked",
        }
    }

    pub(crate) fn from_marker(value: &str) -> Option<Self> {
        [Self::Default, Self::Linked]
            .into_iter()
            .find(|scope| scope.marker() == value)
    }

    /// The names this scope removes.
    pub(crate) fn names(self) -> impl Iterator<Item = &'static str> {
        let linked: &[&[&'static str]] = match self {
            Self::Default => &[],
            Self::Linked => &[TOKENS, CLOUD_SWITCHES, OTHER_SOURCES],
        };
        std::iter::once(ANTHROPIC_API_KEY_ENV)
            .chain(linked.iter().flat_map(|names| names.iter().copied()))
    }

    pub(crate) fn strips(self, name: &str) -> bool {
        self.names().any(|stripped| same_name(stripped, name))
    }

    /// Remove this scope's names from a child's environment.
    pub(super) fn apply(self, command: &mut std::process::Command) {
        for name in self.names() {
            command.env_remove(name);
        }
    }
}

/// Environment names ignore case on Windows only.
pub(super) fn same_name(a: &str, b: &str) -> bool {
    if cfg!(windows) {
        a.eq_ignore_ascii_case(b)
    } else {
        a == b
    }
}

pub(super) fn lookup<'a>(env: &'a HashMap<String, String>, name: &str) -> Option<&'a str> {
    env.get(name)
        .or_else(|| {
            env.iter()
                .find(|(key, _)| same_name(key, name))
                .map(|(_, value)| value)
        })
        .map(String::as_str)
}

/// The host process environment, without entries that are not Unicode.
pub(crate) fn process_env() -> HashMap<String, String> {
    std::env::vars_os()
        .filter_map(|(key, value)| Some((key.into_string().ok()?, value.into_string().ok()?)))
        .collect()
}

/// `env` with `$VAR`, `${VAR}` and `%VAR%` expanded against `base`, as the
/// spawn expands it.
pub(super) fn expanded(
    env: &HashMap<String, String>,
    base: &HashMap<String, String>,
) -> HashMap<String, String> {
    env.iter()
        .map(|(name, value)| {
            let value = crate::pty::env_expand::expand_env_references(value, base, cfg!(windows));
            (name.clone(), value)
        })
        .collect()
}

/// The values Claude Code reads as an enabled switch.
fn is_on(value: &str) -> bool {
    matches!(
        value.trim().to_ascii_lowercase().as_str(),
        "1" | "true" | "yes" | "on"
    )
}

/// The variable that drives auth of a launch with `env` over `host`, in place
/// of the stored login. `ANTHROPIC_API_KEY` never does: it is stripped.
pub(super) fn driving_credential(
    env: &HashMap<String, String>,
    host: &HashMap<String, String>,
) -> Option<&'static str> {
    let value = |name: &str| lookup(env, name).or_else(|| lookup(host, name));
    let set = |name: &&&str| value(name).is_some_and(|value| !value.trim().is_empty());
    let on = |name: &&&str| value(name).is_some_and(is_on);
    TOKENS
        .iter()
        .find(set)
        .or_else(|| CLOUD_SWITCHES.iter().find(on))
        .or_else(|| {
            [
                "CLAUDE_SECURESTORAGE_CONFIG_DIR",
                "ANTHROPIC_PROFILE",
                "ANTHROPIC_FEDERATION_RULE_ID",
            ]
            .iter()
            .find(set)
        })
        .copied()
}

/// Whether `name` takes part in how Claude Code authenticates or reaches its
/// provider.
pub(crate) fn is_auth_env(name: &str) -> bool {
    const PREFIXES: &[&str] = &[
        "ANTHROPIC_",
        "AWS_",
        "AZURE_",
        "GOOGLE_",
        "GCLOUD_",
        "CLOUDSDK_",
        "VERTEX_REGION_",
        "CLAUDE_CODE_OAUTH_",
        "CLAUDE_CODE_USE_",
        "CLAUDE_CODE_SKIP_",
        "CLAUDE_CODE_CLIENT_",
    ];
    const NAMES: &[&str] = &[
        "CLOUD_ML_REGION",
        "CLAUDE_SECURESTORAGE_CONFIG_DIR",
        "CLAUDE_CODE_API_KEY_HELPER_TTL_MS",
        "CLAUDE_CODE_CUSTOM_HEADERS_HELPER_TTL_MS",
        "CLAUDE_CODE_PROXY_AUTH_HELPER_TTL_MS",
        "CLAUDE_CODE_ENABLE_PROXY_AUTH_HELPER",
        "CLAUDE_CODE_ASSUME_FIRST_PARTY_BASE_URL",
        "CLAUDE_CODE_CUSTOM_OAUTH_URL",
        "CLAUDE_CODE_ORGANIZATION_UUID",
        "CLAUDE_CODE_SUBAGENT_MODEL",
        "CLAUDE_CODE_CERT_STORE",
        "CLAUDE_CODE_HTTP_PROXY",
        "CLAUDE_CODE_HTTPS_PROXY",
        "NODE_EXTRA_CA_CERTS",
        "SSL_CERT_FILE",
        "SSL_CERT_DIR",
    ];
    const PROXIES: &[&str] = &["HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY", "NO_PROXY"];
    PREFIXES.iter().any(|prefix| name.starts_with(prefix))
        || NAMES.contains(&name)
        || PROXIES.iter().any(|proxy| proxy.eq_ignore_ascii_case(name))
}

/// The part of a launch's expanded env its login probe runs with.
pub(super) fn probe_env(env: &HashMap<String, String>) -> HashMap<String, String> {
    const LOCATIONS: &[&str] = &["HOME", "USERPROFILE", "APPDATA", "XDG_CONFIG_HOME"];
    env.iter()
        .filter(|(name, _)| {
            let name = if cfg!(windows) {
                name.to_ascii_uppercase()
            } else {
                (*name).clone()
            };
            is_auth_env(&name)
                || StripScope::Linked.strips(&name)
                || LOCATIONS.contains(&name.as_str())
        })
        .map(|(name, value)| (name.clone(), value.clone()))
        .collect()
}

/// Client env of the guarded families below that a launch in API-key mode
/// may still carry.
const API_KEY_MODE_ENV: &[&str] = &[
    "ANTHROPIC_MODEL",
    "ANTHROPIC_DEFAULT_MODEL",
    "ANTHROPIC_SMALL_FAST_MODEL",
    "ANTHROPIC_DEFAULT_OPUS_MODEL",
    "ANTHROPIC_DEFAULT_SONNET_MODEL",
    "ANTHROPIC_DEFAULT_HAIKU_MODEL",
    "ANTHROPIC_DEFAULT_FABLE_MODEL",
    "CLAUDE_CODE_SUBAGENT_MODEL",
    "CLAUDE_CODE_EFFORT_LEVEL",
    "CLAUDE_CODE_MAX_OUTPUT_TOKENS",
    "CLAUDE_CODE_MAX_TURNS",
    "CLAUDE_CODE_MAX_RETRIES",
    "CLAUDE_CODE_THINKING_DISPLAY",
    "CLAUDE_CODE_AUTO_COMPACT_WINDOW",
    "CLAUDE_CODE_DISABLE_1M_CONTEXT",
    "CLAUDE_CODE_DISABLE_ADAPTIVE_THINKING",
    "CLAUDE_CODE_DISABLE_AUTO_MEMORY",
    "CLAUDE_CODE_DISABLE_BACKGROUND_TASKS",
    "CLAUDE_CODE_DISABLE_CRON",
    "CLAUDE_CODE_DISABLE_EXPERIMENTAL_BETAS",
    "CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC",
    "CLAUDE_CODE_DISABLE_TERMINAL_TITLE",
    "CLAUDE_CODE_DISABLE_THINKING",
    "CLAUDE_CODE_ENABLE_PROMPT_SUGGESTION",
    "CLAUDE_CODE_ENABLE_TASKS",
    "CLAUDE_CODE_ENABLE_TODO_TOOLS",
    "MAX_THINKING_TOKENS",
    "MAX_MCP_OUTPUT_TOKENS",
    "MCP_TIMEOUT",
    "MCP_TOOL_TIMEOUT",
    "API_TIMEOUT_MS",
    "BASH_DEFAULT_TIMEOUT_MS",
    "BASH_MAX_TIMEOUT_MS",
    "BASH_MAX_OUTPUT_LENGTH",
    "DISABLE_AUTOUPDATER",
    "DISABLE_AUTO_COMPACT",
    "DISABLE_COMPACT",
    "DISABLE_ERROR_REPORTING",
    "DISABLE_INTERLEAVED_THINKING",
    "DISABLE_NON_ESSENTIAL_MODEL_CALLS",
    "DISABLE_PROMPT_CACHING",
    "DISABLE_TELEMETRY",
    "ENABLE_TOOL_SEARCH",
    "NO_COLOR",
    "NO_BROWSER",
    "TZ",
    "LANG",
    "LC_ALL",
    "LC_CTYPE",
];

/// Whether client variable `name` could redirect the traffic of a process
/// that holds the host's API key, load code into it or choose its settings.
/// A project's own variables, such as `GITHUB_TOKEN`, are not of these.
fn guards_api_key(name: &str) -> bool {
    const PREFIXES: &[&str] = &[
        "ANTHROPIC_",
        "CLAUDE",
        "ACP_",
        "NODE_",
        "NPM_",
        "BUN_",
        "UV_",
        "OTEL_",
        "OPENSSL_",
        "SSL_",
        "CURL_",
        "LD_",
        "DYLD_",
        "GCONV_",
        "MALLOC_",
        "XDG_",
        "GIT_CONFIG",
        "BASH_FUNC_",
        "ELECTRON_",
        "USE_",
        "ENABLE_",
        "DISABLE_",
        "FALLBACK_",
        "VERTEX_",
        "BEDROCK_",
    ];
    const NAMES: &[&str] = &[
        "PATH",
        "PATHEXT",
        "HOME",
        "USERPROFILE",
        "HOMEDRIVE",
        "HOMEPATH",
        "APPDATA",
        "LOCALAPPDATA",
        "PROGRAMDATA",
        "PROGRAMFILES",
        "SYSTEMROOT",
        "COMSPEC",
        "SHELL",
        "ENV",
        "BASH_ENV",
        "ZDOTDIR",
        "TMPDIR",
        "TMP",
        "TEMP",
        "HOSTALIASES",
        "RES_OPTIONS",
        "LOCALDOMAIN",
        "REQUESTS_CA_BUNDLE",
        "IS_SANDBOX",
        "DEBUG",
        "DEBUG_SDK",
    ];
    let name = name.to_ascii_uppercase();
    PREFIXES.iter().any(|prefix| name.starts_with(prefix))
        || NAMES.contains(&name.as_str())
        || name.ends_with("_PROXY")
        || name.starts_with("PROXY_")
}

/// Drop every client variable API-key mode does not allow. Returns the
/// dropped names, sorted.
pub(super) fn retain_api_key_mode_env(env: &mut HashMap<String, String>) -> Vec<String> {
    let mut dropped = Vec::new();
    env.retain(|name, _| {
        let keep = API_KEY_MODE_ENV.contains(&name.as_str()) || !guards_api_key(name);
        if !keep {
            dropped.push(name.clone());
        }
        keep
    });
    dropped.sort();
    dropped
}

/// Dropped names for a log line: bounded, and without control characters.
pub(super) fn loggable_names(names: &[String]) -> String {
    const SHOWN: usize = 20;
    let mut line = names
        .iter()
        .take(SHOWN)
        .map(|name| {
            name.chars()
                .take(64)
                .map(|c| if c.is_ascii_graphic() { c } else { '?' })
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join(", ");
    if names.len() > SHOWN {
        line.push_str(&format!(" and {} more", names.len() - SHOWN));
    }
    line
}

#[cfg(test)]
#[path = "auth_env_tests.rs"]
mod tests;
