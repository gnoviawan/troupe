use super::*;

#[test]
fn server_secrets_are_known_by_name() {
    for name in [
        "TROUPE_WEB_AUTH_TOKEN",
        "TERMUL_WEB_AUTH_TOKEN",
        "troupe_web_auth_token",
        "TROUPE_SERVER_TOKEN",
        "TROUPE_HOST_LOCAL_TOKEN",
        "TERMUL_PLAN_TOKEN",
        "TERMUL_SESSION_NONCE",
        "TROUPE_CONNECT_SECRET",
        "TROUPE_API_KEY",
    ] {
        assert!(is_server_secret(name), "{name}");
    }
    for name in [
        "TROUPE_SERVER",
        "TROUPE_TOKEN",
        "TROUPE_RUNE_PUBKEY",
        "TROUPE_ACP_TURN_TIMEOUT_SECS",
        "TERMUL_STRIP_CODEX_API_CREDENTIALS",
        "TERMUL_STRIP_CLAUDE_CREDENTIALS",
        "GITHUB_TOKEN",
        "OPENAI_API_KEY",
        "MAX_THINKING_TOKENS",
    ] {
        assert!(!is_server_secret(name), "{name}");
    }
}

fn removed(command: &Command, name: &str) -> bool {
    command
        .get_envs()
        .any(|(key, value)| key == name && value.is_none())
}

#[test]
fn scrubbing_removes_secrets_and_scoped_credentials() {
    let mut command = Command::new("agent");
    command
        .env("TROUPE_SERVER_TOKEN", "secret")
        .env("ANTHROPIC_AUTH_TOKEN", "t");
    let env = [EnvVariable::new(STRIP_CLAUDE_CREDENTIALS, "linked")];
    assert!(withheld(&env, STRIP_CLAUDE_CREDENTIALS));
    assert!(withheld(&env, "ANTHROPIC_AUTH_TOKEN"));
    assert!(withheld(&env, CLAUDE_API_KEY_LAUNCH));
    assert!(!withheld(&env, "CLAUDE_CONFIG_DIR"));
    scrub(&mut command, &env);
    for name in [
        "TROUPE_SERVER_TOKEN",
        "TROUPE_WEB_AUTH_TOKEN",
        "TERMUL_WEB_AUTH_TOKEN",
        "ANTHROPIC_API_KEY",
        "ANTHROPIC_AUTH_TOKEN",
    ] {
        assert!(removed(&command, name), "{name}");
    }
}

#[test]
fn an_unknown_marker_strips_nothing_and_stays_out() {
    let env = [EnvVariable::new(STRIP_CLAUDE_CREDENTIALS, "other")];
    assert!(withheld(&env, STRIP_CLAUDE_CREDENTIALS));
    assert!(!withheld(&env, "ANTHROPIC_API_KEY"));
}
