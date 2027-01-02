//! What the env of one Codex launch says: expanded paths, a model provider
//! override and a default auth request. The rules follow codex-acp
//! (`src/index.ts`, `providerStartupConfig`, `isCodexAuthRequest`).

use std::collections::HashMap;

use serde_json::{Map, Value};

pub(super) const CODEX_PATH_ENV: &str = "CODEX_PATH";
pub(super) const CODEX_CONFIG_ENV: &str = "CODEX_CONFIG";
const MODEL_PROVIDER_ENV: &str = "MODEL_PROVIDER";
const DEFAULT_AUTH_REQUEST_ENV: &str = "DEFAULT_AUTH_REQUEST";
/// The provider that uses the Codex login.
const OPENAI_PROVIDER: &str = "openai";
/// Auth methods codex-acp accepts in `DEFAULT_AUTH_REQUEST`.
const AUTH_METHODS: &[&str] = &["api-key", "chat-gpt", "chat-gpt-device-code", "gateway"];

/// The env a Codex child gets, read once before launch preparation changes
/// anything. Values can hold secrets, so this type has no `Debug`.
pub(super) struct LaunchEnv {
    /// The project env with references expanded.
    project: HashMap<String, String>,
    /// The host process env the child inherits.
    host: HashMap<String, String>,
}

impl LaunchEnv {
    /// Expand `project` against the host env, as the spawn path does.
    pub(super) fn read(project: &HashMap<String, String>) -> Self {
        Self::with_host(project, host_env())
    }

    pub(super) fn with_host(
        project: &HashMap<String, String>,
        host: HashMap<String, String>,
    ) -> Self {
        let project = crate::pty::env_expand::expand_custom_env(
            project.clone(),
            &host,
            cfg!(target_os = "windows"),
        );
        Self { project, host }
    }

    /// The expanded project env.
    pub(super) fn project(&self) -> &HashMap<String, String> {
        &self.project
    }

    pub(super) fn codex_path(&self) -> Option<&str> {
        self.project.get(CODEX_PATH_ENV).map(String::as_str)
    }

    pub(super) fn project_path(&self) -> Option<&str> {
        super::project_path_override(&self.project)
    }

    /// The value the child sees: the project value, else the inherited one.
    pub(super) fn effective(&self, name: &str) -> Option<&str> {
        self.project
            .get(name)
            .or_else(|| self.host.get(name))
            .map(String::as_str)
            .filter(|value| !value.trim().is_empty())
    }

    /// `CODEX_CONFIG` as a JSON object.
    pub(super) fn codex_config(&self) -> Option<Map<String, Value>> {
        match serde_json::from_str(self.effective(CODEX_CONFIG_ENV)?) {
            Ok(Value::Object(config)) => Some(config),
            _ => None,
        }
    }

    /// The provider `MODEL_PROVIDER`, else `model_provider` in
    /// `CODEX_CONFIG`, selects.
    pub(super) fn provider(&self) -> Option<ProviderOverride> {
        let config = self.codex_config().unwrap_or_default();
        let id = self
            .effective(MODEL_PROVIDER_ENV)
            .or_else(|| config.get("model_provider").and_then(Value::as_str))
            .filter(|id| !id.trim().is_empty())?
            .to_string();
        let definition = config
            .get("model_providers")
            .and_then(|providers| providers.get(&id))
            .and_then(Value::as_object)
            .cloned();
        Some(ProviderOverride { id, definition })
    }

    /// Whether the env moves the launch off the provider of the Codex login.
    pub(super) fn overrides_provider(&self) -> bool {
        self.provider()
            .is_some_and(|provider| provider.id != OPENAI_PROVIDER)
    }

    /// Whether the project env sets a `DEFAULT_AUTH_REQUEST` that codex-acp
    /// accepts. Only the project env counts: an inherited request is not one
    /// the project chose for its home.
    pub(super) fn has_default_auth_request(&self) -> bool {
        self.project
            .get(DEFAULT_AUTH_REQUEST_ENV)
            .and_then(|raw| serde_json::from_str::<Value>(raw).ok())
            .is_some_and(|request| {
                request
                    .get("methodId")
                    .and_then(Value::as_str)
                    .is_some_and(|method| AUTH_METHODS.contains(&method))
            })
    }
}

/// The host process env. Non-Unicode entries are skipped, as on the spawn
/// path.
fn host_env() -> HashMap<String, String> {
    std::env::vars_os()
        .filter_map(|(key, value)| Some((key.into_string().ok()?, value.into_string().ok()?)))
        .collect()
}

/// A model provider selected by the launch env.
pub(super) struct ProviderOverride {
    pub(super) id: String,
    /// The `model_providers.<id>` table of `CODEX_CONFIG`.
    definition: Option<Map<String, Value>>,
}

impl ProviderOverride {
    /// The `-c` overrides codex-acp starts `codex app-server` with, so
    /// `account/read` answers for the same provider. Header values and a
    /// bearer token do not change that answer and stay out of the arguments.
    pub(super) fn app_server_args(&self) -> Vec<String> {
        let mut args = vec![
            "-c".to_string(),
            format!("model_provider={}", toml_string(&self.id)),
        ];
        if let Some(definition) = &self.definition {
            let mut definition = definition.clone();
            definition.remove("http_headers");
            definition.remove("experimental_bearer_token");
            if let Some(table) = to_toml(&Value::Object(definition)) {
                args.push("-c".to_string());
                args.push(format!("model_providers.{}={table}", self.id));
            }
        }
        args
    }
}

fn toml_string(value: &str) -> String {
    // JSON string escapes are valid in a TOML basic string. TOML also wants
    // DEL escaped.
    Value::String(value.to_string())
        .to_string()
        .replace('\u{7f}', "\\u007f")
}

/// `value` as inline TOML. `null` has no TOML form and is left out.
fn to_toml(value: &Value) -> Option<String> {
    match value {
        Value::Null => None,
        Value::String(text) => Some(toml_string(text)),
        Value::Bool(_) | Value::Number(_) => Some(value.to_string()),
        Value::Array(items) => {
            let items: Vec<String> = items.iter().filter_map(to_toml).collect();
            Some(format!("[{}]", items.join(", ")))
        }
        Value::Object(table) => {
            let entries: Vec<String> = table
                .iter()
                .filter_map(|(key, item)| {
                    Some(format!("{} = {}", toml_string(key), to_toml(item)?))
                })
                .collect();
            Some(format!("{{ {} }}", entries.join(", ")))
        }
    }
}

#[cfg(test)]
#[path = "launch_env_unit_tests.rs"]
mod tests;
