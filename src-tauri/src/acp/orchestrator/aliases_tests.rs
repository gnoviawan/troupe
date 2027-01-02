use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use serde_json::{json, Map, Value};

use crate::acp::config::AgentConfig;
use crate::acp::orchestrator::{OrchestratorEngine, SubagentProfile};
use crate::automation::agents::{AgentRegistry, FILE_NAME};
use crate::web::store::{StorePolicy, WebStore};

const CURRENT: &str = "acp-registry:opencode";
const LEGACY: &str = "acp-registry:opencode-v2";

fn config(id: &str, command: &str) -> AgentConfig {
    AgentConfig {
        config_id: Some(id.to_string()),
        name: "OpenCode".to_string(),
        command: command.to_string(),
        args: vec!["acp".to_string()],
        env: HashMap::new(),
        allow_terminal: false,
    }
}

fn text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

/// A program file under `dir`, returned as its path.
fn program(dir: &Path, relative: &str) -> String {
    let path = dir.join(relative);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, "").unwrap();
    text(&path)
}

/// An engine whose manifest holds `(id, version)` installs under
/// `<root>/acp-registry-binaries/<id>/opencode`.
async fn engine(
    dir: &Path,
    known: &[AgentConfig],
    installs: &[(&str, &str)],
    saved: Option<&[AgentConfig]>,
) -> OrchestratorEngine {
    let registry = AgentRegistry::open(dir.join(FILE_NAME));
    for config in known {
        registry.record(config);
    }
    let root = dir.join("acp-registry-binaries");
    std::fs::create_dir_all(&root).unwrap();
    let agents: Map<String, Value> = installs
        .iter()
        .map(|(id, version)| {
            let command = program(&root, &format!("{id}/opencode"));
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
    let catalog = crate::acp::AcpCatalogService::open(dir.join("catalog"))
        .await
        .unwrap();
    let install = crate::acp::install::AcpInstallService::open(root, catalog)
        .await
        .unwrap();
    let mut engine = OrchestratorEngine::new(
        Arc::new(crate::acp::manager::AcpManager::new(Vec::new())),
        dir.to_path_buf(),
        Some(install),
        tokio::runtime::Handle::current(),
    );
    if let Some(saved) = saved {
        let store = WebStore::open(dir.join("store.json"), StorePolicy::default()).unwrap();
        let data: Vec<Value> = saved
            .iter()
            .map(|c| json!({"id": c.config_id, "configId": c.config_id, "name": c.name, "command": c.command, "args": c.args}))
            .collect();
        store
            .replace_as_host(
                "shared/lww/acp/agents",
                json!({"_version": 1, "data": data}),
                1,
            )
            .unwrap();
        engine.store = Some(Arc::new(store));
    }
    engine
}

fn managed(dir: &Path, id: &str) -> String {
    text(&dir.join("acp-registry-binaries").join(id).join("opencode"))
}

fn keys(engine: &OrchestratorEngine) -> Vec<String> {
    engine
        .launchable()
        .agents()
        .iter()
        .map(|agent| agent.key.clone())
        .collect()
}

#[tokio::test]
async fn alias_a_legacy_install_resolves_under_both_ids() {
    let dir = tempfile::tempdir().unwrap();
    let engine = engine(dir.path(), &[], &[("opencode-v2", "2.0.25")], None).await;
    assert_eq!(keys(&engine), vec![CURRENT]);
    for id in [CURRENT, LEGACY] {
        let config = engine.launch_config(id).expect("crew finds OpenCode");
        assert_eq!(config.command, managed(dir.path(), "opencode-v2"));
        assert_eq!(config.config_id.as_deref(), Some(CURRENT));
        assert!(engine.launch_config_in(id, "p").is_some());
    }
    assert_eq!(engine.canonical_agent("opencode"), CURRENT);
    assert_eq!(engine.canonical_agent("opencode-v2"), CURRENT);
}

#[tokio::test]
async fn alias_both_installs_list_one_agent_and_prefer_2x() {
    let dir = tempfile::tempdir().unwrap();
    let installs = [("opencode", "1.18.30"), ("opencode-v2", "2.0.25")];
    let engine = engine(dir.path(), &[], &installs, None).await;
    assert_eq!(keys(&engine), vec![CURRENT]);
    assert_eq!(engine.list_agents().len(), 1);
    let config = engine.launch_config(CURRENT).unwrap();
    assert_eq!(config.command, managed(dir.path(), "opencode-v2"));
}

#[tokio::test]
async fn alias_a_saved_legacy_config_keeps_its_id_beside_a_new_install() {
    let dir = tempfile::tempdir().unwrap();
    let saved = [config(LEGACY, &managed(dir.path(), "opencode"))];
    let installs = [("opencode", "2.7.0"), ("opencode-v2", "2.0.25")];
    let engine = engine(dir.path(), &[], &installs, Some(&saved)).await;
    assert_eq!(keys(&engine), vec![LEGACY]);
    let config = engine.launch_config_in(CURRENT, "p").unwrap();
    assert_eq!(config.config_id.as_deref(), Some(LEGACY));
}

#[tokio::test]
async fn alias_a_disabled_profile_under_the_other_id_still_holds() {
    let dir = tempfile::tempdir().unwrap();
    let saved = [config(CURRENT, &program(dir.path(), "bin/opencode"))];
    let engine = engine(dir.path(), &[], &[], Some(&saved)).await;
    engine
        .update_settings(|settings| {
            settings.profiles.push(SubagentProfile {
                enabled: false,
                ..SubagentProfile::default_for(LEGACY)
            });
        })
        .unwrap();
    let listed = engine.list_agents();
    assert_eq!(listed.len(), 1, "{listed:?}");
    assert_eq!(listed[0].agent_id, LEGACY);
    assert_eq!(listed[0].agent, CURRENT);
    assert!(!listed[0].allowed);
    let launchable = engine.launchable();
    let settings = engine.settings_view();
    for id in [CURRENT, LEGACY] {
        let found = launchable
            .find(&settings, id)
            .expect("the profile is found");
        assert!(!found.profile.enabled);
    }
}

#[tokio::test]
async fn alias_an_implicit_profile_answers_to_the_legacy_id() {
    let dir = tempfile::tempdir().unwrap();
    let saved = [config(CURRENT, &program(dir.path(), "bin/opencode"))];
    let engine = engine(dir.path(), &[], &[], Some(&saved)).await;
    let found = engine
        .launchable()
        .find(&engine.settings_view(), LEGACY)
        .expect("an interrupted run finds its profile");
    assert_eq!(found.profile.id, CURRENT);
    assert!(engine.launch_config(LEGACY).is_some());
}

#[tokio::test]
async fn stale_the_old_package_layout_follows_the_update() {
    let dir = tempfile::tempdir().unwrap();
    let old = text(
        &dir.path()
            .join("acp-registry-binaries/opencode/package/bin/opencode"),
    );
    let engine = engine(
        dir.path(),
        &[config(CURRENT, &old)],
        &[("opencode", "2.7.0")],
        None,
    )
    .await;
    let config = engine.launch_config(CURRENT).unwrap();
    assert_eq!(config.command, managed(dir.path(), "opencode"));
}

#[tokio::test]
async fn stale_a_recorded_path_follows_the_saved_config() {
    let dir = tempfile::tempdir().unwrap();
    let external = program(dir.path(), "bin/opencode");
    let saved = [config(CURRENT, &managed(dir.path(), "opencode"))];
    let engine = engine(
        dir.path(),
        &[config(CURRENT, &external)],
        &[("opencode", "2.7.0")],
        Some(&saved),
    )
    .await;
    let config = engine.launch_config(CURRENT).unwrap();
    assert_eq!(config.command, managed(dir.path(), "opencode"));
}

#[tokio::test]
async fn stale_a_path_set_by_hand_stays() {
    let dir = tempfile::tempdir().unwrap();
    let own = program(dir.path(), "mine/opencode");
    let saved = [config(CURRENT, &own)];
    let engine = engine(
        dir.path(),
        &[config(CURRENT, &managed(dir.path(), "opencode"))],
        &[("opencode", "2.7.0")],
        Some(&saved),
    )
    .await;
    assert_eq!(engine.launch_config(CURRENT).unwrap().command, own);
}
