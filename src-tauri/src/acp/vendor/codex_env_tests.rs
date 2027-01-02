use super::*;

fn config(value: &str) -> Value {
    serde_json::from_str(value).unwrap()
}

fn sent(env: &[EnvVariable], base: &HashMap<String, String>) -> String {
    let found: Vec<_> = env.iter().filter(|v| v.name == CODEX_CONFIG).collect();
    assert_eq!(found.len(), 1);
    crate::pty::env_expand::expand_env_references(&found[0].value, base, false)
}

#[test]
fn a_launch_without_config_gets_the_default() {
    let mut env = Vec::new();
    prepare_over(&mut env, &HashMap::new());
    assert_eq!(
        config(&env[0].value),
        json!({ "thread_unload_delay_secs": 0 })
    );
}

#[test]
fn no_mcp_server_entry_is_added() {
    let merged = config(&merged("{}").unwrap().unwrap());
    assert!(merged.get("mcp_servers").is_none());
}

#[test]
fn the_users_values_stay() {
    let mut env = vec![EnvVariable::new(CODEX_CONFIG, r#"{"model":"gpt-5.5"}"#)];
    prepare_over(&mut env, &HashMap::new());
    assert_eq!(
        config(&env[0].value),
        json!({ "model": "gpt-5.5", "thread_unload_delay_secs": 0 })
    );

    let own = r#"{ "thread_unload_delay_secs": 30 }"#;
    let mut env = vec![EnvVariable::new(CODEX_CONFIG, own)];
    prepare_over(&mut env, &HashMap::new());
    assert_eq!(env[0].value, own);
}

#[test]
fn hook_state_survives_the_merge() {
    let given = json!({ "hooks": { "state": {
        "/<session-flags>/config.toml:pre_tool_use:0:0": { "trusted_hash": "sha256:ab" } } } });
    let mut env = vec![EnvVariable::new(CODEX_CONFIG, given.to_string())];
    prepare_over(&mut env, &HashMap::new());
    let got = config(&sent(&env, &HashMap::new()));
    assert_eq!(got["hooks"], given["hooks"]);
    assert_eq!(got["thread_unload_delay_secs"], 0);
}

#[test]
fn invalid_config_is_left_alone() {
    for bad in ["{nope", "[1]", "null", " "] {
        let mut env = vec![EnvVariable::new(CODEX_CONFIG, bad)];
        prepare_over(&mut env, &HashMap::new());
        assert_eq!(env[0].value, bad);
    }
}

#[test]
fn inherited_config_keeps_its_text() {
    let inherited = r#"{"developer_instructions":"cost $HOME and 5%HOME%"}"#;
    let base = HashMap::from([
        (CODEX_CONFIG.to_string(), inherited.to_string()),
        ("HOME".to_string(), "/home/u".to_string()),
    ]);
    let mut env = Vec::new();
    let seen = prepare_over(&mut env, &base);
    let got = config(&sent(&env, &base));
    assert_eq!(got["developer_instructions"], "cost $HOME and 5%HOME%");
    assert_eq!(got["thread_unload_delay_secs"], 0);
    assert_eq!(config(&seen.get(CODEX_CONFIG).unwrap()), got);
}

#[test]
fn references_in_the_agents_config_expand_once() {
    let base = HashMap::from([("MODEL".to_string(), "m$1".to_string())]);
    let mut env = vec![EnvVariable::new(CODEX_CONFIG, r#"{"model":"$MODEL"}"#)];
    prepare_over(&mut env, &base);
    assert_eq!(config(&sent(&env, &base))["model"], "m$1");
}

#[test]
fn only_entries_with_a_transport_define_a_server() {
    let env = Env(HashMap::from([(
        CODEX_CONFIG.to_string(),
        json!({
            "mcp_servers": { "a": { "command": "x" }, "b": { "tool_timeout_sec": 9 } },
            "mcp_servers.c.url": "http://c",
            "mcp_servers.d.tool_timeout_sec": 9,
            "mcp_servers.e": { "url": "http://e" },
        })
        .to_string(),
    )]));
    let mut names = defined_servers(&env);
    names.sort();
    assert_eq!(names, ["a", "c", "e"]);
}
