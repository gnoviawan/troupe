//! Unix tests for stripping inherited Codex and Antigravity credentials from a child process.
//!
//! The child is `sh`, so this module is compiled only on Unix.

use agent_client_protocol::v1::schema::EnvVariable;

use super::apply_stdio_env;

fn print_credentials() -> std::process::Command {
    let mut command = std::process::Command::new("sh");
    command.arg("-c").arg(
        "printf '%s|%s|%s' \"$OPENAI_API_KEY\" \"$CODEX_ACCESS_TOKEN\" \"$TERMUL_STRIP_CODEX_API_CREDENTIALS\"",
    );
    command.env("OPENAI_API_KEY", "host-key");
    command.env("CODEX_ACCESS_TOKEN", "host-token");
    command
}

#[test]
fn account_mode_removes_inherited_api_credentials_from_the_child() {
    let mut command = print_credentials();
    apply_stdio_env(
        &mut command,
        &[
            EnvVariable::new(crate::acp::codex_agent::STRIP_CODEX_API_CREDENTIALS, "1"),
            EnvVariable::new("CODEX_HOME", "/tmp/codex-home"),
        ],
    );
    let output = command.output().expect("sh");
    assert!(output.status.success());
    assert_eq!(String::from_utf8(output.stdout).unwrap(), "||");
}

#[test]
fn without_the_marker_an_inherited_api_credential_stays() {
    let mut command = print_credentials();
    apply_stdio_env(
        &mut command,
        &[EnvVariable::new("CODEX_HOME", "/tmp/codex-home")],
    );
    let output = command.output().expect("sh");
    assert!(output.status.success());
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        "host-key|host-token|"
    );
}

fn print_google_credentials() -> std::process::Command {
    let mut command = std::process::Command::new("sh");
    command.arg("-c").arg(
        "printf '%s|%s|%s|%s' \"$GEMINI_API_KEY\" \"$GOOGLE_API_KEY\" \"$TERMUL_STRIP_ANTIGRAVITY_API_CREDENTIALS\" \"$OPENAI_API_KEY\"",
    );
    command.env("GEMINI_API_KEY", "host-gemini");
    command.env("GOOGLE_API_KEY", "host-google");
    command.env("OPENAI_API_KEY", "host-key");
    command
}

#[test]
fn antigravity_account_mode_removes_inherited_google_credentials_only() {
    let mut command = print_google_credentials();
    apply_stdio_env(
        &mut command,
        &[
            EnvVariable::new(
                crate::acp::antigravity_agent::STRIP_ANTIGRAVITY_API_CREDENTIALS,
                "1",
            ),
            EnvVariable::new("GEMINI_API_KEY", "project-gemini"),
            EnvVariable::new("GEMINI_HOME", "/tmp/gemini-home"),
        ],
    );
    let output = command.output().expect("sh");
    assert!(output.status.success());
    // The Codex credential is not the Antigravity marker's to remove.
    assert_eq!(String::from_utf8(output.stdout).unwrap(), "|||host-key");
}

#[test]
fn without_the_antigravity_marker_google_credentials_stay() {
    let mut command = print_google_credentials();
    apply_stdio_env(
        &mut command,
        &[EnvVariable::new("GEMINI_HOME", "/tmp/gemini-home")],
    );
    let output = command.output().expect("sh");
    assert!(output.status.success());
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        "host-gemini|host-google||host-key"
    );
}

#[test]
fn stdio_env_expands_references_against_host_env() {
    let home = std::env::var("HOME").expect("HOME is set");
    let mut command = std::process::Command::new("sh");
    command.arg("-c").arg("printf '%s' \"$EXPAND_ME\"");
    apply_stdio_env(
        &mut command,
        &[EnvVariable::new("EXPAND_ME", "$HOME/expanded")],
    );
    let output = command.output().expect("sh");
    assert!(output.status.success());
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        format!("{home}/expanded")
    );
}

#[test]
fn account_mode_removes_every_inherited_codex_credential() {
    let names = [
        "CODEX_API_KEY",
        "DEFAULT_AUTH_REQUEST",
        "OPENAI_FEDERATION_RULE_ID",
        "OPENAI_IDENTITY_TOKEN_FILE",
        "OPENAI_IDENTITY_TOKEN_SOURCE",
        "OPENAI_SPIFFE_AUDIENCE",
        "OPENAI_SPIFFE_ID",
        "OPENAI_WORKLOAD_IDENTITY_CONTEXT",
    ];
    let mut command = std::process::Command::new("env");
    let mut env = vec![EnvVariable::new(
        crate::acp::codex_agent::STRIP_CODEX_API_CREDENTIALS,
        "1",
    )];
    for name in names {
        command.env(name, "host-secret");
        env.push(EnvVariable::new(name, "project-secret"));
    }
    apply_stdio_env(&mut command, &env);
    let output = command.output().expect("env");
    let output = String::from_utf8(output.stdout).unwrap();
    for name in names {
        assert!(
            !output.lines().any(|line| line.starts_with(&format!("{name}="))),
            "{name} reached the child"
        );
    }
}

fn child_env(inherited: &[(&str, &str)], env: &[(&str, &str)], show: &str) -> String {
    let mut command = std::process::Command::new("sh");
    command.arg("-c").arg(format!("printf '%s' \"{show}\""));
    command.envs(inherited.iter().copied());
    let env: Vec<EnvVariable> = env.iter().map(|(k, v)| EnvVariable::new(*k, *v)).collect();
    apply_stdio_env(&mut command, &env);
    String::from_utf8(command.output().expect("sh").stdout).unwrap()
}

#[test]
fn f11_the_claude_marker_drops_inherited_credentials() {
    let host = [
        ("ANTHROPIC_API_KEY", "key"),
        ("CLAUDE_CODE_OAUTH_TOKEN", "tok"),
        ("CLAUDE_CODE_USE_BEDROCK", "1"),
    ];
    let show = "$ANTHROPIC_API_KEY|$CLAUDE_CODE_OAUTH_TOKEN|$CLAUDE_CODE_USE_BEDROCK|$TERMUL_STRIP_CLAUDE_CREDENTIALS";
    let marker = "TERMUL_STRIP_CLAUDE_CREDENTIALS";
    assert_eq!(child_env(&host, &[(marker, "default")], show), "|tok|1|");
    assert_eq!(
        child_env(
            &host,
            &[(marker, "linked"), ("CLAUDE_CODE_OAUTH_TOKEN", "project")],
            show
        ),
        "|||"
    );
    assert_eq!(child_env(&host, &[], show), "key|tok|1|");
}

#[test]
fn i12_server_secrets_never_reach_an_agent() {
    let host = [
        ("TROUPE_WEB_AUTH_TOKEN", "a"),
        ("TERMUL_WEB_AUTH_TOKEN", "b"),
        ("TROUPE_SERVER_TOKEN", "c"),
        ("TROUPE_HOST_LOCAL_TOKEN", "d"),
        ("TROUPE_SERVER", "1"),
    ];
    let show = "$TROUPE_WEB_AUTH_TOKEN$TERMUL_WEB_AUTH_TOKEN$TROUPE_SERVER_TOKEN$TROUPE_HOST_LOCAL_TOKEN|$TROUPE_SERVER";
    assert_eq!(
        child_env(&host, &[("TROUPE_WEB_AUTH_TOKEN", "again")], show),
        "|1"
    );
}
