use serde_json::json;

use super::super::{
    compute_catalog_agent, overlay_installed, BundledAgent, CatalogSource, HostCapability,
};
use super::*;

const PLATFORM: &str = "linux-x86_64";

fn target() -> Value {
    json!({
        "archive": "https://example.com/claude-agent-acp-linux-x64.tar.gz",
        "cmd": "./claude-agent-acp",
        "sha256": "A".repeat(64),
    })
}

fn distribution(target: Value) -> Value {
    json!({
        "npx": { "package": "@agentclientprotocol/claude-agent-acp@0.120.1" },
        "binary": { PLATFORM: target },
    })
}

fn catalog(node_major: Option<u64>, npm: bool, distribution: Value) -> AcpCatalog {
    let host = HostCapability {
        os: "linux".into(),
        arch: "x86_64".into(),
        runtimes: CatalogRuntimeAvailability {
            node_major,
            npm,
            ..Default::default()
        },
    };
    let agent = BundledAgent {
        id: "claude-acp".into(),
        name: "Claude Agent".into(),
        version: "0.120.1".into(),
        description: String::new(),
        distribution,
    };
    let agents = vec![compute_catalog_agent(
        &agent,
        &host,
        PLATFORM,
        CatalogSource::Bundled,
    )];
    let mut catalog = AcpCatalog { host, agents };
    sync_reason(&mut catalog);
    catalog
}

fn installed(command: &str) -> crate::acp::install::InstalledAgent {
    crate::acp::install::InstalledAgent {
        agent_id: "claude-acp".into(),
        version: "0.120.1".into(),
        platform_target: PLATFORM.into(),
        sha256: String::new(),
        command: command.into(),
        args: Vec::new(),
        installed_at: 0,
    }
}

#[test]
fn npm_stays_the_default_when_node_and_npm_are_there() {
    let catalog = catalog(Some(22), true, distribution(target()));
    assert_eq!(
        catalog.agents[0].status,
        SupportedAcpAgentStatus::InstallRequired
    );
    assert_eq!(catalog.agents[0].runtime_requirements, ["node", "npm"]);
}

#[test]
fn without_node_or_npm_the_standalone_build_is_offered() {
    for (node, npm) in [(None, false), (Some(20), true), (Some(22), false)] {
        let catalog = catalog(node, npm, distribution(target()));
        assert_eq!(
            catalog.agents[0].status,
            SupportedAcpAgentStatus::InstallRequired
        );
        assert!(catalog.agents[0].runtime_requirements.is_empty());
        assert_eq!(catalog.host.runtimes.unavailable_reason, None);
    }
}

#[test]
fn a_build_that_cannot_be_verified_is_not_offered() {
    let with = |key: &str, value: Value| {
        let mut target = target();
        target[key] = value;
        target
    };
    let mut unsigned = target();
    unsigned.as_object_mut().unwrap().remove("sha256");
    for bad in [
        unsigned,
        with("sha256", json!("abc")),
        with("archive", json!("http://example.com/a.tar.gz")),
        with("cmd", json!("./other")),
        with("cmd", json!("../claude-agent-acp")),
        with("args", json!(["--cli"])),
    ] {
        let catalog = catalog(None, false, distribution(bad.clone()));
        assert_eq!(
            catalog.agents[0].status,
            SupportedAcpAgentStatus::NeedsRuntime,
            "{bad}"
        );
        assert!(catalog.host.runtimes.unavailable_reason.is_some());
    }
}

#[test]
fn an_installed_standalone_build_is_ready_without_node() {
    let mut catalog = catalog(None, false, json!({ "npx": { "package": "x" } }));
    assert!(catalog.host.runtimes.unavailable_reason.is_some());
    overlay_installed(&mut catalog, &[installed("/s/claude-acp/claude-agent-acp")]);
    assert_eq!(catalog.agents[0].status, SupportedAcpAgentStatus::Ready);
    assert_eq!(catalog.host.runtimes.unavailable_reason, None);

    overlay_installed(&mut catalog, &[installed("node")]);
    assert_eq!(
        catalog.agents[0].status,
        SupportedAcpAgentStatus::NeedsRuntime
    );
    assert!(catalog.host.runtimes.unavailable_reason.is_some());
}

#[test]
fn the_bundled_catalog_has_a_usable_standalone_build() {
    let agents = super::super::parse_bundled_catalog().unwrap();
    let claude = agents
        .iter()
        .find(|agent| agent.id == "claude-acp")
        .unwrap();
    for platform in [
        "linux-x86_64",
        "linux-aarch64",
        "darwin-aarch64",
        "darwin-x86_64",
    ] {
        assert!(
            standalone_target(&claude.distribution, platform).is_some(),
            "{platform}"
        );
    }
}
