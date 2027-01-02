use std::path::PathBuf;
use std::collections::HashMap;

use serde_json::{json, Map, Value};

use super::*;
use crate::acp::AcpCatalogService;

struct Host {
    dir: tempfile::TempDir,
    installs: Arc<AcpInstallService>,
}

fn text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn program(path: PathBuf) -> String {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, "").unwrap();
    text(&path)
}

/// A host with `(id, version)` installs at `<root>/<id>/opencode`.
async fn host(installs: &[(&str, &str)], external: bool) -> Host {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join(INSTALL_ROOT);
    std::fs::create_dir_all(&root).unwrap();
    let agents: Map<String, Value> = installs
        .iter()
        .map(|(id, version)| {
            let command = program(root.join(id).join("opencode"));
            let record =
                json!({"agentId": id, "version": version, "command": command, "args": ["acp"]});
            (id.to_string(), record)
        })
        .collect();
    std::fs::write(
        root.join("installed.json"),
        json!({"schemaVersion": 1, "agents": agents}).to_string(),
    )
    .unwrap();
    let catalog = AcpCatalogService::open(dir.path().join("catalog"))
        .await
        .unwrap();
    let found = external.then(|| ExternalOpenCode {
        path: program(dir.path().join("bin").join("opencode")).into(),
        version: "2.7.0".to_string(),
    });
    catalog.set_external_opencode_for_test(found);
    let installs = AcpInstallService::open(root, catalog).await.unwrap();
    Host { dir, installs }
}

fn config(id: &str, command: &str) -> AgentConfig {
    AgentConfig {
        config_id: Some(id.to_string()),
        name: "OpenCode".to_string(),
        command: command.to_string(),
        args: vec!["acp".to_string()],
        env: HashMap::from([("KEY".to_string(), "value".to_string())]),
        allow_terminal: false,
    }
}

impl Host {
    fn managed(&self, relative: &str) -> String {
        let mut path = self.installs.root().to_path_buf();
        path.extend(relative.split('/'));
        text(&path)
    }

    fn outside(&self, relative: &str) -> String {
        let mut path = self.dir.path().to_path_buf();
        path.extend(relative.split('/'));
        text(&path)
    }

    /// The command both refresh paths give.
    async fn launched(&self, command: &str) -> String {
        let mut now = config("acp-registry:opencode", command);
        refresh_now(&mut now, &self.installs);
        let mut later = config("acp-registry:opencode-v2", command);
        refresh(&mut later, &self.installs).await;
        assert_eq!(now.command, later.command);
        assert_eq!(later.config_id.as_deref(), Some("acp-registry:opencode-v2"));
        assert_eq!(later.env["KEY"], "value");
        later.command
    }
}

#[tokio::test]
async fn stale_managed_paths_follow_the_current_install() {
    let host = host(&[("opencode", "2.7.0"), ("opencode-v2", "2.0.25")], false).await;
    let current = host.managed("opencode/opencode");
    for stale in [
        host.managed("opencode/package/bin/opencode"),
        host.managed("opencode-v2/opencode"),
        host.outside("old-data/acp-registry-binaries/opencode/package/bin/opencode"),
        current.clone(),
    ] {
        assert_eq!(host.launched(&stale).await, current);
    }
}

#[tokio::test]
async fn a_path_set_by_hand_stays_until_it_is_gone() {
    let host = host(&[("opencode", "2.7.0")], false).await;
    let own = program(host.outside("mine/opencode").into());
    assert_eq!(host.launched(&own).await, own);
    assert_eq!(host.launched("opencode").await, "opencode");
    assert_eq!(host.launched("rel/opencode").await, "rel/opencode");
    std::fs::remove_file(&own).unwrap();
    assert_eq!(host.launched(&own).await, host.managed("opencode/opencode"));
}

#[tokio::test]
async fn an_external_2x_binary_replaces_a_1x_install_and_a_gone_path() {
    let host = host(&[("opencode", "1.18.30")], true).await;
    let external = host.outside("bin/opencode");
    assert_eq!(
        host.launched(&host.managed("opencode/opencode")).await,
        external
    );
    assert_eq!(host.launched(&host.outside("nvm/opencode")).await, external);
}

#[tokio::test]
async fn without_a_better_binary_the_path_stays() {
    let only_old = host(&[("opencode", "1.18.30")], false).await;
    let old = only_old.managed("opencode/opencode");
    assert_eq!(only_old.launched(&old).await, old);
    assert_eq!(only_old.launched(&only_old.outside("gone")).await, old);

    let empty = host(&[], false).await;
    let gone = empty.managed("opencode/package/bin/opencode");
    assert_eq!(empty.launched(&gone).await, gone);
}

#[tokio::test]
async fn other_agents_and_custom_args_are_left_alone() {
    let host = host(&[("opencode", "2.7.0")], false).await;
    let gone = host.outside("gone");
    for id in ["acp-registry:gemini", "opencode", "mine"] {
        let mut other = config(id, &gone);
        refresh(&mut other, &host.installs).await;
        assert_eq!(other.command, gone);
    }
    let mut custom = config("acp-registry:opencode", &gone);
    custom.args = vec!["acp".to_string(), "--print-logs".to_string()];
    refresh(&mut custom, &host.installs).await;
    assert_eq!(custom.command, host.managed("opencode/opencode"));
    assert_eq!(custom.args, ["acp", "--print-logs"]);
}

#[test]
fn a_recorded_launch_follows_the_saved_config() {
    let saved = [config("acp-registry:opencode", "/new")];
    let mut recorded = config("acp-registry:opencode-v2", "/old");
    let found = saved_config(&saved, "acp-registry:opencode-v2").unwrap();
    follow_saved(&mut recorded, found);
    assert_eq!(recorded.command, "/new");
    assert_eq!(
        recorded.config_id.as_deref(),
        Some("acp-registry:opencode-v2")
    );

    let mut other = config("acp-registry:gemini", "/old");
    follow_saved(&mut other, &config("acp-registry:gemini", "/new"));
    assert_eq!(other.command, "/old");
}
