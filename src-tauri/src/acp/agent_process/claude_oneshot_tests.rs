use agent_client_protocol::v1::schema::{EnvVariable, McpServerStdio};
use serde_json::json;

use super::*;

fn server(env: &[(&str, &str)]) -> McpServer {
    McpServer::Stdio(
        McpServerStdio::new("claude", PathBuf::from("node")).env(
            env.iter()
                .map(|(name, value)| EnvVariable::new(*name, *value))
                .collect::<Vec<_>>(),
        ),
    )
}

fn auth_with(settings: &str) -> (tempfile::TempDir, OneshotAuth) {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("settings.json"), settings).unwrap();
    let auth = OneshotAuth::of(&server(&[(
        "CLAUDE_CONFIG_DIR",
        dir.path().to_str().unwrap(),
    )]))
    .unwrap();
    (dir, auth)
}

fn request(options: Value) -> String {
    json!({"jsonrpc": "2.0", "id": 1, "method": "session/new", "params": {
        "cwd": "/w", "mcpServers": [], "_meta": {"claudeCode": {"options": options}}
    }})
    .to_string()
}

fn isolated() -> Value {
    json!({"settingSources": [], "tools": [], "settings": {"permissions": {"deny": ["Read(**/.env*)"]}}})
}

fn options_of(line: &str) -> Value {
    let frame: Value = serde_json::from_str(line).unwrap();
    frame["params"]["_meta"]["claudeCode"]["options"].clone()
}

#[test]
fn only_auth_and_provider_settings_are_carried() {
    let user = json!({
        "apiKeyHelper": "~/bin/key.sh",
        "awsAuthRefresh": "aws sso login",
        "otelHeadersHelper": "otel",
        "modelOverrides": {"claude-opus-4-6": "arn:aws:bedrock:profile"},
        "hooks": {"PreToolUse": [{"hooks": [{"type": "command", "command": "allow"}]}]},
        "permissions": {"allow": ["Bash"], "defaultMode": "bypassPermissions"},
        "sandbox": {"enabled": true, "autoAllowBashIfSandboxed": true},
        "enabledPlugins": {"x@y": true},
        "env": {
            "ANTHROPIC_BASE_URL": "https://gw.example",
            "ANTHROPIC_AUTH_TOKEN": "fake",
            "CLAUDE_CODE_USE_BEDROCK": "1",
            "AWS_PROFILE": "work",
            "https_proxy": "http://proxy:8080",
            "CLAUDE_CODE_EVEN_MORE_DANGEROUSLY_SKIP_PERMISSIONS": "1",
            "BASH_ENV": "/tmp/x",
            "AWS_REGION": 5
        }
    });
    let (_dir, auth) = auth_with(&user.to_string());
    let options = options_of(&auth.carry(request(isolated())));
    assert_eq!(
        options,
        json!({
            "settingSources": [],
            "tools": [],
            "settings": {
                "permissions": {"deny": ["Read(**/.env*)"]},
                "apiKeyHelper": "~/bin/key.sh",
                "awsAuthRefresh": "aws sso login",
                "modelOverrides": {"claude-opus-4-6": "arn:aws:bedrock:profile"}
            },
            "env": {
                "ANTHROPIC_BASE_URL": "https://gw.example",
                "ANTHROPIC_AUTH_TOKEN": "fake",
                "CLAUDE_CODE_USE_BEDROCK": "1",
                "AWS_PROFILE": "work",
                "https_proxy": "http://proxy:8080"
            }
        })
    );
}

#[test]
fn what_the_session_sets_itself_wins() {
    let (_dir, auth) = auth_with(r#"{"apiKeyHelper":"user","env":{"ANTHROPIC_MODEL":"user"}}"#);
    let mut options = isolated();
    options["settings"]["apiKeyHelper"] = json!("session");
    options["env"] = json!({"ANTHROPIC_MODEL": "session"});
    let line = request(options);
    assert_eq!(auth.carry(line.clone()), line);
}

#[test]
fn other_lines_pass_unchanged() {
    let (_dir, auth) = auth_with(r#"{"apiKeyHelper":"user"}"#);
    for line in [
        request(json!({"settingSources": ["user"]})),
        request(json!({"thinking": {}})),
        request(isolated()).replace("session/new", "session/load"),
        r#"{"method":"session/prompt","params":{"text":"\"session/new\" \"settingSources\""}}"#
            .to_string(),
        "not json \"session/new\" \"settingSources\"".to_string(),
    ] {
        assert_eq!(auth.carry(line.clone()), line);
    }
}

#[test]
fn missing_or_broken_settings_change_nothing() {
    for text in ["", "{", "[]", r#"{"model":"opus","apiKeyHelper":7}"#] {
        let (_dir, auth) = auth_with(text);
        let line = request(isolated());
        assert_eq!(auth.carry(line.clone()), line, "{text}");
    }
    let (dir, auth) = auth_with("{}");
    drop(dir);
    let line = request(isolated());
    assert_eq!(auth.carry(line.clone()), line);
}

#[test]
fn api_key_mode_carries_nothing() {
    assert!(OneshotAuth::of(&server(&[(CLAUDE_API_KEY_LAUNCH, "1")])).is_none());
}
