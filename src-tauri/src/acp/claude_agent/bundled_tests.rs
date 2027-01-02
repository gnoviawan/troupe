use std::collections::HashMap;

use super::*;

pub(crate) fn executable(path: &Path, body: &str) -> PathBuf {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, body).unwrap();
    crate::acp::archive::mark_executable(path);
    path.to_path_buf()
}

pub(crate) fn npm_cli_path(prefix: &Path) -> PathBuf {
    prefix
        .join("node_modules")
        .join("@anthropic-ai")
        .join(&platform_packages()[0])
        .join(CLI_FILE)
}

/// A verified standalone install under `root`; returns its executable.
pub(crate) fn standalone(root: &Path, cli_body: &str) -> PathBuf {
    let dir = agent_dir(root);
    let name = if cfg!(windows) {
        "claude-agent-acp.exe"
    } else {
        "claude-agent-acp"
    };
    let record = StandaloneRecord {
        version: "0.120.1".into(),
        command: name.into(),
        sha256: "a".repeat(64),
    };
    executable(&dir.join(CLI_FILE), cli_body);
    std::fs::write(
        dir.join(STANDALONE_RECORD),
        serde_json::to_vec(&record).unwrap(),
    )
    .unwrap();
    executable(&dir.join(name), "adapter")
}

fn config(command: &Path, args: &[&str]) -> AgentConfig {
    AgentConfig {
        config_id: Some("acp-registry:claude-acp".into()),
        name: "Claude".into(),
        command: command.to_string_lossy().into_owned(),
        args: args.iter().map(ToString::to_string).collect(),
        env: HashMap::new(),
        allow_terminal: false,
    }
}

#[test]
fn the_named_cli_wins_then_the_bundled_one_then_path() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("root");
    let bin = tmp.path().join("bin");
    let path = bin.to_str().unwrap();
    assert_eq!(resolve_cli(None, Some(&root), path), None);

    let on_path = executable(&bin.join(CLI_FILE), "x");
    assert_eq!(resolve_cli(None, Some(&root), path), Some(on_path.clone()));

    let bundled = executable(&npm_cli_path(&agent_dir(&root)), "x");
    assert_eq!(resolve_cli(None, Some(&root), path), Some(bundled.clone()));
    assert_eq!(resolve_cli(Some(""), Some(&root), path), Some(bundled));
    assert_eq!(resolve_cli(None, None, path), Some(on_path));

    let named = executable(&tmp.path().join("custom").join(CLI_FILE), "x");
    assert_eq!(
        resolve_cli(named.to_str(), Some(&root), path),
        Some(named.clone())
    );
    let missing = tmp.path().join("missing");
    assert_eq!(
        resolve_cli(missing.to_str(), Some(&root), path),
        None,
        "the adapter would fail on it too"
    );
}

#[test]
fn a_nested_platform_package_is_found() {
    let tmp = tempfile::tempdir().unwrap();
    let nested = tmp
        .path()
        .join("node_modules/@agentclientprotocol/claude-agent-acp");
    let cli = executable(&npm_cli_path(&nested), "x");
    assert_eq!(npm_cli(tmp.path()), Some(cli));
}

#[test]
fn only_the_recorded_standalone_executable_is_managed() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("root");
    let command = standalone(&root, "x");
    assert!(has_standalone(&root));
    assert_eq!(bundled_cli(&root), Some(agent_dir(&root).join(CLI_FILE)));
    assert!(is_managed_standalone(&root, &config(&command, &[])));
    assert!(!is_managed_standalone(&root, &config(&command, &["--cli"])));

    let elsewhere = standalone(&tmp.path().join("other"), "x");
    assert!(!is_managed_standalone(&root, &config(&elsewhere, &[])));

    std::fs::remove_file(agent_dir(&root).join(STANDALONE_RECORD)).unwrap();
    assert!(!is_managed_standalone(&root, &config(&command, &[])));
}
