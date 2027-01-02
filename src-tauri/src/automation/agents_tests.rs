use std::collections::HashMap;

use super::agents::{agent_key, AgentRegistry, EnvSplit, KnownAgent, FILE_NAME};
use crate::acp::config::AgentConfig;

fn config(config_id: Option<&str>, name: &str, command: &str) -> AgentConfig {
    AgentConfig {
        config_id: config_id.map(str::to_string),
        name: name.to_string(),
        command: command.to_string(),
        args: vec!["--acp".to_string()],
        env: HashMap::from([("TOKEN".to_string(), "t-1".to_string())]),
        allow_terminal: false,
    }
}

#[test]
fn records_survive_a_reload_and_the_view_hides_the_launch_command() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(FILE_NAME);
    let registry = AgentRegistry::open(path.clone());
    registry.record(&config(Some("claude"), "Claude Code", "/usr/bin/old"));
    registry.record(&config(Some("claude"), "Claude Code", "/usr/bin/claude"));
    registry.record(&config(None, "opencode", "opencode"));

    let reloaded = AgentRegistry::open(path);
    assert_eq!(
        reloaded.list(),
        vec![
            KnownAgent {
                agent_id: "claude".to_string(),
                name: "Claude Code".to_string()
            },
            KnownAgent {
                agent_id: "opencode".to_string(),
                name: "opencode".to_string()
            },
        ]
    );
    assert_eq!(
        reloaded.resolve("claude").unwrap().command,
        "/usr/bin/claude"
    );
    assert!(reloaded.resolve("Claude Code").is_none());
    assert_eq!(
        serde_json::to_value(reloaded.list()).unwrap(),
        serde_json::json!([
            { "agent_id": "claude", "name": "Claude Code" },
            { "agent_id": "opencode", "name": "opencode" }
        ])
    );
}

#[test]
fn a_blank_config_id_falls_back_to_the_name() {
    assert_eq!(agent_key(&config(Some("  "), "gemini", "gemini")), "gemini");
    assert_eq!(
        agent_key(&config(Some(" cfg-1 "), "gemini", "gemini")),
        "cfg-1"
    );
}

#[test]
fn a_corrupt_file_starts_empty_and_is_kept_aside() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(FILE_NAME);
    std::fs::write(&path, b"{not json").unwrap();
    let registry = AgentRegistry::open(path);
    assert!(registry.list().is_empty());
    registry.reload();
    assert_eq!(corrupt_backups(dir.path()), 1);
}

fn corrupt_backups(dir: &std::path::Path) -> usize {
    std::fs::read_dir(dir)
        .unwrap()
        .filter(|e| {
            e.as_ref()
                .unwrap()
                .file_name()
                .to_string_lossy()
                .contains(".corrupt-")
        })
        .count()
}

#[test]
fn a_reload_keeps_the_last_good_agents_and_backs_up_each_corrupt_file_once() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(FILE_NAME);
    AgentRegistry::open(path.clone()).record(&config(Some("claude"), "Claude Code", "claude"));
    let reader = AgentRegistry::open(path.clone());

    std::fs::write(&path, b"{not json").unwrap();
    reader.reload();
    reader.reload();
    assert_eq!(reader.resolve("claude").unwrap().command, "claude");
    assert_eq!(corrupt_backups(dir.path()), 1);

    std::fs::write(&path, b"{still not json").unwrap();
    reader.reload();
    assert_eq!(corrupt_backups(dir.path()), 2);

    std::fs::write(&path, br#"{"schema_version":1,"agents":{}}"#).unwrap();
    reader.reload();
    assert!(reader.list().is_empty());
}

#[cfg(unix)]
#[test]
fn the_registry_file_is_owner_only_because_env_can_hold_keys() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(FILE_NAME);
    AgentRegistry::open(path.clone()).record(&config(Some("claude"), "Claude Code", "claude"));
    let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600);
}

fn env(pairs: &[(&str, &str)]) -> HashMap<String, String> {
    pairs
        .iter()
        .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
        .collect()
}

fn with_env(id: &str, pairs: &[(&str, &str)]) -> AgentConfig {
    AgentConfig {
        env: env(pairs),
        ..config(Some(id), id, "/usr/bin/agent")
    }
}

fn split(agent: &[(&str, &str)], project: &[(&str, &str)]) -> EnvSplit {
    EnvSplit {
        agent: Some(env(agent).into_iter().collect()),
        project: Some(env(project).into_iter().collect()),
    }
}

fn env_in(registry: &AgentRegistry, id: &str, project: Option<&str>) -> HashMap<String, String> {
    registry.resolve_for(id, project).unwrap().env
}

#[test]
fn each_project_gets_its_own_env_back_after_a_reload() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(FILE_NAME);
    let registry = AgentRegistry::open(path.clone());
    registry.record_spawn(
        &with_env("c", &[("K", "a")]),
        Some("a"),
        EnvSplit::default(),
    );
    registry.record_spawn(
        &with_env("c", &[("K", "b")]),
        Some("b"),
        EnvSplit::default(),
    );

    let reloaded = AgentRegistry::open(path);
    assert_eq!(env_in(&reloaded, "c", Some("a")), env(&[("K", "a")]));
    assert_eq!(env_in(&reloaded, "c", Some("b")), env(&[("K", "b")]));
    assert!(env_in(&reloaded, "c", Some("other")).is_empty());
    assert!(env_in(&reloaded, "c", None).is_empty());
    assert!(env_in(&reloaded, "c", Some("__unassigned__")).is_empty());
    // What an older host would read holds no project's env.
    assert!(reloaded.resolve("c").unwrap().env.is_empty());
}

#[test]
fn a_split_env_reaches_other_agents_of_the_project_and_keeps_the_agents_own() {
    let registry = AgentRegistry::in_memory();
    let own = [("OWN", "1"), ("REF", "$K")];
    registry.record_spawn(
        &with_env("c", &[("K", "a"), ("OWN", "1"), ("REF", "a")]),
        Some("a"),
        split(&own, &[("K", "a")]),
    );
    registry.record_spawn(&with_env("d", &[]), Some("b"), split(&[], &[]));

    assert_eq!(env_in(&registry, "c", Some("b")), env(&[("OWN", "1")]));
    assert_eq!(env_in(&registry, "d", Some("a")), env(&[("K", "a")]));

    // A newer env of the project, told by another agent's spawn, wins.
    registry.record_spawn(
        &with_env("d", &[("K", "a2")]),
        Some("a"),
        split(&[], &[("K", "a2")]),
    );
    assert_eq!(
        env_in(&registry, "c", Some("a")),
        env(&[("K", "a2"), ("OWN", "1"), ("REF", "a2")])
    );
}

#[test]
fn an_older_clients_env_is_split_by_the_agents_known_env() {
    let registry = AgentRegistry::in_memory();
    registry.record_spawn(&with_env("c", &[("OWN", "1")]), None, EnvSplit::default());
    registry.record_spawn(
        &with_env("c", &[("OWN", "1"), ("K", "a")]),
        Some("a"),
        EnvSplit::default(),
    );
    assert_eq!(env_in(&registry, "c", Some("b")), env(&[("OWN", "1")]));
    let other = registry.with_project_env(with_env("d", &[]), Some("a"));
    assert_eq!(other.env, env(&[("K", "a")]));
}

#[test]
fn a_legacy_entry_gives_no_env_of_unknown_origin() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(FILE_NAME);
    let legacy = serde_json::json!({
        "schema_version": 1,
        "agents": { "c": with_env("c", &[("K", "someone-elses")]) }
    });
    std::fs::write(&path, legacy.to_string()).unwrap();
    let registry = AgentRegistry::open(path.clone());

    assert!(env_in(&registry, "c", Some("a")).is_empty());
    assert!(env_in(&registry, "c", None).is_empty());
    let own = env(&[("OWN", "1")]);
    assert_eq!(
        registry.resolve_in("c", Some("a"), Some(&own)).unwrap().env,
        own
    );

    // Saving another agent does not make the legacy entry trusted.
    registry.record_spawn(&with_env("d", &[]), Some("a"), EnvSplit::default());
    assert!(env_in(&AgentRegistry::open(path), "c", Some("a")).is_empty());
}

#[test]
fn a_malformed_split_is_ignored_and_debug_hides_values() {
    let read = EnvSplit::from_payload(&serde_json::json!({
        "agentEnv": { "K": "hidden-value" },
        "projectEnv": ["nope"]
    }));
    assert!(read.agent.is_some());
    assert!(read.project.is_none());
    assert!(!format!("{read:?}").contains("hidden-value"));
    assert_eq!(
        EnvSplit::from_payload(&serde_json::json!({})),
        EnvSplit::default()
    );
}
