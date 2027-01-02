use std::collections::HashMap;

use serde_json::json;

use super::*;
use crate::acp::antigravity_agent::ANTIGRAVITY_ACP_CONFIG_ID;

const HOME_ENV: &str = if cfg!(windows) { "USERPROFILE" } else { "HOME" };

fn args(list: &[&str]) -> Vec<String> {
    list.iter().map(|arg| (*arg).to_string()).collect()
}

fn cli(list: &[&str]) -> AgentConfig {
    AgentConfig {
        config_id: Some(ANTIGRAVITY_ACP_CONFIG_ID.to_string()),
        name: "Antigravity".to_string(),
        command: "agy".to_string(),
        args: args(list),
        env: HashMap::new(),
        allow_terminal: false,
    }
}

fn save(gemini: &Path, settings: impl AsRef<[u8]>) {
    let dir = gemini.join(CLI_DIR);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join(SETTINGS_FILE), settings).unwrap();
}

fn check_settings(bytes: &[u8]) -> Result<(), Refusal> {
    read_settings(bytes)?.map_or(Ok(()), |rules| rules.check())
}

fn check(settings: Value) -> Result<(), Refusal> {
    check_settings(settings.to_string().as_bytes())
}

fn settings_path(args: &[String], home: Option<&Path>) -> Option<PathBuf> {
    Folders::of(args, home).map(|folders| folders.cli.join(SETTINGS_FILE))
}

fn guard_of(gemini: &Path) -> CliGuard {
    CliGuard::of(&cli(&["acp", "--gemini-dir", gemini.to_str().unwrap()])).unwrap()
}

/// `config` of a scripted agent, started as `agy acp` with `gemini` as its
/// home. The first argument has to be `acp`, so a script wraps the agent.
#[cfg(unix)]
pub(crate) fn as_cli_launch(mut config: AgentConfig, gemini: &Path) -> AgentConfig {
    let quoted = |text: &str| format!("'{}'", text.replace('\'', "'\\''"));
    let command: Vec<String> = std::iter::once(&config.command)
        .chain(&config.args)
        .map(|part| quoted(part))
        .collect();
    std::fs::create_dir_all(gemini).unwrap();
    let script = gemini.join("fake-agy");
    // Written by another process: a child that a parallel test forks would
    // hold the file open, and running it would fail as busy.
    let written = std::process::Command::new("sh")
        .args([
            "-c",
            r#"printf '#!/bin/sh\nexec %s\n' "$1" > "$0" && chmod 755 "$0""#,
        ])
        .arg(&script)
        .arg(command.join(" "))
        .status()
        .unwrap();
    assert!(written.success());
    config.config_id = Some(ANTIGRAVITY_ACP_CONFIG_ID.to_string());
    config.command = script.to_string_lossy().into_owned();
    config.args = args(&["acp", "--gemini-dir", gemini.to_str().unwrap()]);
    config
}

#[cfg(unix)]
pub(crate) fn save_settings(gemini: &Path, settings: &Value) {
    save(gemini, settings.to_string());
}

#[test]
fn only_an_agy_acp_launch_is_guarded() {
    assert!(CliGuard::of(&cli(&["acp"])).is_some());
    assert!(CliGuard::of(&cli(&[])).is_none());
    assert!(CliGuard::of(&cli(&["mock.py", "acp"])).is_none());
    let mut other = cli(&["acp"]);
    other.config_id = Some("acp-registry:opencode".to_string());
    assert!(CliGuard::of(&other).is_none());
}

#[test]
fn settings_that_ask_pass() {
    for settings in [
        json!({}),
        json!(null),
        json!({"toolPermission": "request-review", "agentMode": "auto"}),
        json!({"toolPermission": "strict"}),
        json!({"toolPermission": ""}),
        json!({"toolPermission": null, "permissions": null}),
        json!({"permissions": {"allow": null, "ask": []}}),
        json!({"permissions": {"allow": ["read_file(*)"], "deny": ["command(rm)"]}}),
        json!({"artifactReviewPolicy": "always-proceed"}),
        // `strict` asks also where an allow rule matches.
        json!({"toolPermission": "strict", "permissions": {"allow": ["command(*)"]}}),
    ] {
        assert_eq!(check(settings.clone()), Ok(()), "{settings}");
    }
}

#[test]
fn a_policy_that_proceeds_is_refused() {
    for policy in ["always-proceed", "proceed-in-sandbox"] {
        assert_eq!(
            check(json!({"toolPermission": policy})),
            Err(Refusal::Policy(policy))
        );
    }
}

#[test]
fn an_allow_rule_is_refused_unless_everything_of_its_action_asks() {
    for action in GUARDED {
        let allow = json!([format!("{action}(regex:npm run (build|test))")]);
        let all = json!([format!("{action}(*)")]);
        let refused = Err(Refusal::AllowRule(action));
        assert_eq!(check(json!({"permissions": {"allow": allow}})), refused);
        assert_eq!(check(json!({"permissions": {"allow": all}})), refused);
        assert_eq!(
            check(json!({"permissions": {"allow": allow, "ask": all}})),
            Ok(())
        );
        assert_eq!(
            check(json!({"permissions": {"allow": allow, "deny": all}})),
            Ok(())
        );
        for partial in [
            format!("{action}(git)"),
            format!("{action}(git*)"),
            "read_file(*)".to_string(),
            // The CLI ignores these spellings.
            format!("{}(*)", action.to_uppercase()),
            format!("{action}( * )"),
        ] {
            assert_eq!(
                check(json!({"permissions": {"allow": allow, "ask": [partial]}})),
                refused,
                "{partial}"
            );
        }
    }
    assert_eq!(
        check(json!({"permissions": {
            "allow": ["command(git)", "mcp(github/*)"], "ask": ["command(*)"]}})),
        Err(Refusal::AllowRule("mcp"))
    );
    assert_eq!(
        check(json!({"toolPermission": "Strict", "permissions": {"allow": ["command(*)"]}})),
        Err(Refusal::AllowRule("command"))
    );
}

#[test]
fn malformed_settings_are_refused() {
    for text in [
        "",
        "{",
        "[]",
        "// note\n{}",
        r#"{"toolPermission": 1}"#,
        r#"{"permissions": []}"#,
        r#"{"permissions": {"allow": "command(*)"}}"#,
        r#"{"permissions": {"allow": [1]}}"#,
        r#"{"permissions": {"ask": {}}}"#,
    ] {
        assert_eq!(
            check_settings(text.as_bytes()),
            Err(Refusal::Malformed),
            "{text}"
        );
    }
}

#[test]
fn the_settings_file_is_read_at_each_check() {
    let dir = tempfile::tempdir().unwrap();
    let guard = guard_of(dir.path());
    assert_eq!(guard.check("test"), Ok(()), "no file means the defaults");
    save(dir.path(), r#"{"toolPermission":"always-proceed"}"#);
    assert_eq!(guard.check("test"), Err(Refusal::Policy("always-proceed")));
    save(dir.path(), "\u{feff}{\"toolPermission\":\"strict\"}");
    assert_eq!(guard.check("test"), Ok(()));
    save(
        dir.path(),
        "\u{feff}{\"toolPermission\":\"always-proceed\"}",
    );
    assert_eq!(guard.check("test"), Err(Refusal::Policy("always-proceed")));
}

#[test]
fn unreadable_settings_are_refused() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join(CLI_DIR).join(SETTINGS_FILE)).unwrap();
    assert_eq!(guard_of(dir.path()).check("test"), Err(Refusal::Unreadable));

    let dir = tempfile::tempdir().unwrap();
    save(dir.path(), vec![b' '; MAX_SETTINGS_BYTES as usize + 1]);
    assert_eq!(guard_of(dir.path()).check("test"), Err(Refusal::Unreadable));

    let nowhere = CliGuard {
        skips_permissions: false,
        folders: Folders::of(&args(&["acp"]), None),
    };
    assert_eq!(nowhere.check("test"), Err(Refusal::Unreadable));
}

#[cfg(unix)]
#[test]
fn a_link_to_nothing_is_unreadable() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join(CLI_DIR)).unwrap();
    let link = dir.path().join(CLI_DIR).join(SETTINGS_FILE);
    std::os::unix::fs::symlink(dir.path().join("gone"), link).unwrap();
    assert_eq!(guard_of(dir.path()).check("test"), Err(Refusal::Unreadable));
}

#[test]
fn the_skip_flag_is_refused_also_under_strict() {
    let dir = tempfile::tempdir().unwrap();
    save(dir.path(), r#"{"toolPermission":"strict"}"#);
    let gemini = dir.path().to_str().unwrap();
    let with = |flag: &str| {
        CliGuard::of(&cli(&["acp", "--gemini-dir", gemini, flag]))
            .unwrap()
            .check("test")
    };
    for flag in [
        "--dangerously-skip-permissions",
        "-dangerously-skip-permissions",
        "--dangerously-skip-permissions=true",
        "--dangerously-skip-permissions=1",
    ] {
        assert_eq!(with(flag), Err(Refusal::SkipFlag), "{flag}");
    }
    assert_eq!(with("--dangerously-skip-permissions=false"), Ok(()));
    assert_eq!(with("--process-per-session"), Ok(()));
}

#[test]
fn the_settings_are_where_the_launch_puts_them() {
    let home = std::env::temp_dir().join("home");
    let other = std::env::temp_dir().join("other");
    let named = format!("--gemini_dir={}", other.display());
    let at = |list: &[&str]| settings_path(&args(list), Some(&home)).unwrap();
    let under = |dir: PathBuf| dir.join(SETTINGS_FILE);
    assert_eq!(at(&["acp"]), under(home.join(".gemini").join(CLI_DIR)));
    assert_eq!(at(&["acp", &named]), under(other.join(CLI_DIR)));
    assert_eq!(
        at(&["acp", "--gemini-dir", "rel"]),
        under(home.join("rel").join(CLI_DIR))
    );
    assert_eq!(
        at(&["acp", "--app-data-dir", "data", "--cli_dir_name=sub"]),
        under(home.join(".gemini").join("data").join("sub"))
    );
    // An absolute folder needs no home.
    assert!(settings_path(&args(&["acp", &named]), None).is_some());
}

#[test]
fn the_default_folder_is_in_the_home_the_agent_gets() {
    let home = tempfile::tempdir().unwrap();
    save(
        &home.path().join(".gemini"),
        r#"{"permissions":{"allow":["write_file(*)"]}}"#,
    );
    let mut config = cli(&["acp"]);
    config.env.insert(
        HOME_ENV.to_string(),
        home.path().to_string_lossy().into_owned(),
    );
    let guard = CliGuard::of(&config).unwrap();
    assert_eq!(guard.check("test"), Err(Refusal::AllowRule("write_file")));
    assert!(!format!("{guard:?}").contains(CLI_DIR));
}

#[test]
fn a_refusal_says_what_to_do_and_names_no_target() {
    let refusal =
        check(json!({"permissions": {"allow": ["write_file(/home/me/secret)"]}})).unwrap_err();
    let message = refusal.message();
    assert!(message.contains("allow rule for write_file"), "{message}");
    assert!(message.contains("write_file(*)"), "{message}");
    assert!(!message.contains("secret"), "{message}");
    for refusal in [
        Refusal::SkipFlag,
        Refusal::Policy("always-proceed"),
        Refusal::AllowRule("mcp"),
        Refusal::Unreadable,
        Refusal::Malformed,
    ] {
        assert!(refusal
            .remedy()
            .starts_with(|c: char| c.is_ascii_lowercase()));
        assert!(!refusal.message().contains("  "));
    }
}

fn save_in(gemini: &Path, file: &str, content: &str) {
    let path = gemini.join(file);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, content).unwrap();
}

#[test]
fn shared_rules_count_with_those_of_the_settings() {
    let dir = tempfile::tempdir().unwrap();
    let guard = guard_of(dir.path());
    let shared = |content: Value| save_in(dir.path(), "config/config.json", &content.to_string());
    shared(json!({"plugins": {"swarm": {"enabled": true}}}));
    assert_eq!(guard.check("test"), Ok(()));

    let grants = json!({"allow": ["command(npm)"]});
    let refused = Err(Refusal::AllowRule("command"));
    shared(json!({"user_settings": {"global_permission_grants": grants}}));
    assert_eq!(guard.check("test"), refused);
    shared(json!({"userSettings": {"globalPermissionGrants": grants}}));
    assert_eq!(guard.check("test"), refused);
    save(dir.path(), r#"{"permissions":{"ask":["command(*)"]}}"#);
    assert_eq!(guard.check("test"), Ok(()));
    save(dir.path(), r#"{"toolPermission":"strict"}"#);
    assert_eq!(guard.check("test"), Ok(()));

    save(dir.path(), r#"{"permissions":{"allow":["mcp(*)"]}}"#);
    shared(json!({"userSettings": {"globalPermissionGrants": {"deny": ["mcp(*)"]}}}));
    assert_eq!(guard.check("test"), Ok(()));
    // The CLI ignores a shared file that is no JSON.
    save_in(dir.path(), "config/config.json", "{");
    assert_eq!(guard.check("test"), Err(Refusal::AllowRule("mcp")));
}

#[test]
fn the_rules_of_the_default_project_count() {
    let dir = tempfile::tempdir().unwrap();
    let guard = guard_of(dir.path());
    let project = |id: &str, action: &str| {
        let grants = json!({"permissionGrants": {"allow": [format!("{action}(*)")]}});
        let content = json!({"id": id, "permissionGrants": grants}).to_string();
        save_in(dir.path(), &format!("config/projects/{id}.json"), &content);
    };
    project("other", "mcp");
    assert_eq!(guard.check("test"), Ok(()));
    project("default-cli-project", "command");
    assert_eq!(guard.check("test"), Err(Refusal::AllowRule("command")));

    let cached = "antigravity-cli/cache/default_project_id.txt";
    save_in(dir.path(), cached, "other\n");
    assert_eq!(guard.check("test"), Err(Refusal::AllowRule("mcp")));
    save_in(dir.path(), cached, "../other");
    assert_eq!(guard.check("test"), Err(Refusal::AllowRule("command")));
}
