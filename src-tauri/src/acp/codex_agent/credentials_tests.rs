use std::collections::HashMap;

use super::*;

#[test]
fn the_list_covers_the_known_credential_names() {
    for name in [
        "OPENAI_API_KEY",
        "CODEX_ACCESS_TOKEN",
        "CODEX_API_KEY",
        "DEFAULT_AUTH_REQUEST",
        "OPENAI_FEDERATION_RULE_ID",
        "OPENAI_IDENTITY_TOKEN_FILE",
    ] {
        assert!(is_credential(name), "{name}");
    }
    assert!(!is_credential("CODEX_HOME"));
    assert!(!is_credential("CODEX_CONFIG"));
}

#[test]
fn strip_env_keeps_other_variables() {
    let mut env: HashMap<String, String> = STRIPPED_CREDENTIALS
        .iter()
        .map(|name| ((*name).to_string(), "secret".to_string()))
        .collect();
    env.insert("CODEX_HOME".to_string(), "/home".to_string());
    strip_env(&mut env);
    assert_eq!(env.len(), 1);
    assert!(env.contains_key("CODEX_HOME"));
}

#[test]
fn strip_command_removes_every_name() {
    let mut command = std::process::Command::new("codex");
    strip_command(&mut command);
    let removed: Vec<_> = command
        .get_envs()
        .filter(|(_, value)| value.is_none())
        .map(|(name, _)| name.to_string_lossy().into_owned())
        .collect();
    assert_eq!(removed.len(), STRIPPED_CREDENTIALS.len());
    for name in STRIPPED_CREDENTIALS {
        assert!(removed.iter().any(|gone| gone == name), "{name}");
    }
}
