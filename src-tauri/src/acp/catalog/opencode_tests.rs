use serde_json::json;

use super::*;
use crate::acp::catalog::{
    overlay_installed, CatalogRuntimeAvailability, CatalogSource, HostCapability,
};
use crate::acp::install::InstalledAgent;

fn catalog() -> AcpCatalog {
    AcpCatalog {
        host: HostCapability {
            os: "linux".to_string(),
            arch: "x86_64".to_string(),
            runtimes: CatalogRuntimeAvailability::default(),
        },
        agents: vec![CatalogAgent {
            id: "opencode".to_string(),
            name: "OpenCode".to_string(),
            version: "2.6.0".to_string(),
            description: String::new(),
            source: CatalogSource::Bundled,
            distribution: json!({}),
            runtime_requirements: Vec::new(),
            status: SupportedAcpAgentStatus::InstallRequired,
            platform_targets: Vec::new(),
            installed: None,
        }],
    }
}

fn record(id: &str, version: &str) -> InstalledAgent {
    InstalledAgent {
        agent_id: id.to_string(),
        version: version.to_string(),
        platform_target: "linux-x86_64".to_string(),
        sha256: String::new(),
        command: format!("/managed/{id}"),
        args: vec!["acp".to_string()],
        installed_at: 0,
    }
}

fn external() -> ExternalOpenCode {
    ExternalOpenCode {
        path: "/usr/local/bin/opencode".into(),
        version: "2.7.0".to_string(),
    }
}

async fn resolved(installs: &[InstalledAgent], found: Option<ExternalOpenCode>) -> CatalogAgent {
    let dir = tempfile::tempdir().unwrap();
    let service = AcpCatalogService::open(dir.path().join("catalog"))
        .await
        .unwrap();
    service.set_external_opencode_for_test(found);
    let mut catalog = catalog();
    overlay_installed(&mut catalog, installs);
    service.apply_external_opencode(&mut catalog).await;
    catalog.agents.remove(0)
}

fn external_wire() -> serde_json::Value {
    json!({
        "command": "/usr/local/bin/opencode",
        "args": ["acp"],
        "external": true,
        "externalVersion": "2.7.0"
    })
}

#[tokio::test]
async fn an_external_binary_reports_its_own_version_and_no_managed_one() {
    let agent = resolved(&[], Some(external())).await;
    assert_eq!(agent.status, SupportedAcpAgentStatus::Ready);
    assert_eq!(agent.version, "2.6.0");
    assert_eq!(
        serde_json::to_value(agent.installed).unwrap(),
        external_wire()
    );
}

#[tokio::test]
async fn a_miss_leaves_install_required() {
    let agent = resolved(&[], None).await;
    assert_eq!(agent.status, SupportedAcpAgentStatus::InstallRequired);
    assert!(agent.installed.is_none());
}

#[tokio::test]
async fn a_managed_2x_install_wins_over_an_external_binary() {
    let agent = resolved(&[record("opencode", "2.5.0")], Some(external())).await;
    assert_eq!(
        serde_json::to_value(agent.installed).unwrap(),
        json!({"command": "/managed/opencode", "args": ["acp"], "version": "2.5.0"})
    );
}

#[tokio::test]
async fn an_external_2x_binary_wins_over_a_managed_1x_install() {
    let agent = resolved(&[record("opencode", "1.18.30")], Some(external())).await;
    assert_eq!(
        serde_json::to_value(agent.installed).unwrap(),
        external_wire()
    );
}

#[tokio::test]
async fn a_managed_1x_install_stays_when_nothing_newer_exists() {
    let agent = resolved(&[record("opencode", "1.18.30")], None).await;
    let info = agent.installed.unwrap();
    assert_eq!(info.command, "/managed/opencode");
    assert_eq!(info.version.as_deref(), Some("1.18.30"));
}

#[tokio::test]
async fn a_legacy_2x_install_wins_over_a_1x_install() {
    let installs = [
        record("opencode", "1.18.30"),
        record("opencode-v2", "2.0.25"),
    ];
    let info = resolved(&installs, Some(external()))
        .await
        .installed
        .unwrap();
    assert_eq!(info.command, "/managed/opencode-v2");
    assert_eq!(info.version.as_deref(), Some("2.0.25"));
}
