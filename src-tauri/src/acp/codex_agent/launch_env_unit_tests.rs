use super::*;

fn map(entries: &[(&str, &str)]) -> HashMap<String, String> {
    entries
        .iter()
        .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
        .collect()
}

fn env(project: &[(&str, &str)], host: &[(&str, &str)]) -> LaunchEnv {
    LaunchEnv::with_host(&map(project), map(host))
}

#[test]
fn references_expand_against_the_host_env() {
    let env = env(
        &[
            ("CODEX_HOME", "$ROOT/a"),
            ("CODEX_PATH", "${ROOT}/codex"),
            ("PATH", "%ROOT%/bin"),
        ],
        &[("ROOT", "/srv")],
    );
    assert_eq!(env.project()["CODEX_HOME"], "/srv/a");
    assert_eq!(env.codex_path(), Some("/srv/codex"));
    assert_eq!(env.project_path(), Some("/srv/bin"));
}

#[test]
fn model_provider_wins_over_codex_config() {
    let config = r#"{"model_provider":"custom"}"#;
    assert!(env(&[("CODEX_CONFIG", config)], &[]).overrides_provider());
    let both = env(
        &[("CODEX_CONFIG", config), ("MODEL_PROVIDER", "openai")],
        &[],
    );
    assert!(!both.overrides_provider());
}

#[test]
fn an_inherited_provider_counts_and_the_project_value_wins() {
    let host = [("MODEL_PROVIDER", "ollama")];
    assert!(env(&[], &host).overrides_provider());
    assert!(!env(&[("MODEL_PROVIDER", "openai")], &host).overrides_provider());
    assert!(!env(&[], &[]).overrides_provider());
    assert!(!env(&[("CODEX_CONFIG", r#"{"model_provider":3}"#)], &[]).overrides_provider());
}

#[test]
fn only_a_known_project_auth_request_counts() {
    for method in AUTH_METHODS {
        let request = format!(r#"{{"methodId":"{method}"}}"#);
        assert!(env(&[("DEFAULT_AUTH_REQUEST", &request)], &[]).has_default_auth_request());
        assert!(!env(&[], &[("DEFAULT_AUTH_REQUEST", &request)]).has_default_auth_request());
    }
    for request in ["", "{", "null", "{}", r#"{"methodId":"other"}"#] {
        assert!(!env(&[("DEFAULT_AUTH_REQUEST", request)], &[]).has_default_auth_request());
    }
}

#[test]
fn provider_args_carry_the_definition_without_secrets() {
    let config = r#"{"model_provider":"gw","model_providers":{"gw":{"name":"G\"W","request_max_retries":2,"requires_openai_auth":false,"query_params":null,"http_headers":{"A":"s1"},"experimental_bearer_token":"s2"}}}"#;
    let provider = env(&[("CODEX_CONFIG", config)], &[]).provider().unwrap();
    let args = provider.app_server_args();
    assert_eq!(args[..3], ["-c", r#"model_provider="gw""#, "-c"]);
    let table = &args[3];
    assert!(table.starts_with("model_providers.gw={ "), "{table}");
    assert!(table.contains(r#""name" = "G\"W""#), "{table}");
    assert!(table.contains(r#""request_max_retries" = 2"#), "{table}");
    assert!(
        table.contains(r#""requires_openai_auth" = false"#),
        "{table}"
    );
    for hidden in ["s1", "s2", "query_params"] {
        assert!(!table.contains(hidden), "{table}");
    }
    let builtin = env(&[("MODEL_PROVIDER", "ollama")], &[])
        .provider()
        .unwrap();
    assert_eq!(
        builtin.app_server_args(),
        ["-c", r#"model_provider="ollama""#]
    );
}
