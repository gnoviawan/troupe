use serde_json::{Value, json};

use crate::selector::{StoredConfig, SupportedEntry, resolve_catalog_entries};
use crate::settings::agents::{CheckReason, Origin, Registry, Step, Updates, drift};
use crate::setup::agents::{Status, action, detail, status};

const ID: &str = "acp-registry:opencode";
const OWN: &str = "/home/u/.opencode/bin/opencode";
const MANAGED: &str = "/data/acp-registry-binaries/opencode/opencode";

fn distribution() -> Value {
    json!({ "binary": { "linux-x86_64": { "cmd": "./opencode", "archive": "https://example.com/o.tar.gz", "args": ["acp"] } } })
}

fn catalog(installed: Value) -> Value {
    json!({ "host": { "os": "linux", "arch": "x86_64", "runtimes": {} }, "agents": [
        { "id": "opencode", "name": "OpenCode", "version": "2.6.0", "status": "ready", "distribution": distribution(), "installed": installed }
    ] })
}

fn external() -> Value {
    catalog(json!({ "command": OWN, "args": ["acp"], "external": true, "externalVersion": "2.7.0" }))
}

fn managed() -> Value {
    catalog(json!({ "command": MANAGED, "args": ["acp"], "version": "2.6.0" }))
}

fn saved(id: &str, command: &str) -> StoredConfig {
    StoredConfig::from_value(&json!({ "id": id, "configId": id, "name": "OpenCode", "command": command, "args": ["acp"], "env": {} })).expect("a config")
}

fn entry(catalog: &Value, configs: &[StoredConfig]) -> SupportedEntry {
    resolve_catalog_entries(Some(catalog), configs).remove(0)
}

fn registry() -> Registry {
    let mut registry = Registry::default();
    let snapshot = json!({ "source": "network", "agents": [{ "id": "opencode", "name": "OpenCode", "version": "2.8.0", "distribution": distribution() }] });
    registry.on_snapshot(CheckReason::Background, &snapshot).expect("a snapshot");
    registry
}

#[test]
fn an_external_binary_shows_its_version_and_no_update() {
    for configs in [vec![], vec![saved(ID, OWN)], vec![saved("acp-registry:opencode-v2", OWN)]] {
        let row = entry(&external(), &configs);
        assert_eq!(row.version, "2.7.0");
        let found = drift(&registry(), std::slice::from_ref(&row));
        assert!(found.updates.is_empty() && found.latest.is_empty(), "{found:?}");
        let state = status(&row, None);
        assert_eq!(state, Status::Ready);
        assert_eq!(detail(&row, state), "v2.7.0 · Found on this computer");
        assert_eq!(action(state, false, false), None);
    }
}

#[test]
fn the_external_mark_alone_stops_an_update() {
    let both = catalog(json!({ "command": OWN, "args": ["acp"], "version": "2.7.0", "external": true, "externalVersion": "2.7.0" }));
    assert!(drift(&registry(), &[entry(&both, &[saved(ID, OWN)])]).updates.is_empty());

    let mut updates = Updates::default();
    let target = registry().target()[0].clone();
    updates.start(ID, target, Some(&json!({ "id": ID })), true, Origin::Settings).expect("a run");
    let steps = updates.catalog_read(&Ok(external()));
    assert!(matches!(steps.as_slice(), [Step::Failed { .. }]), "{steps:?}");
}

#[test]
fn a_managed_install_still_offers_its_update() {
    let row = entry(&managed(), &[saved(ID, MANAGED)]);
    assert_eq!(detail(&row, Status::Ready), "v2.6.0");
    assert_eq!(drift(&registry(), &[row]).updates[ID].to_version, "2.8.0");
}

#[test]
fn another_saved_path_shows_no_version() {
    let row = entry(&external(), &[saved(ID, "/opt/mine/opencode")]);
    assert_eq!(row.version, "");
    assert_eq!(detail(&row, Status::Ready), "Found on this computer");
    assert_eq!(row.config.expect("a config").command, "/opt/mine/opencode");
}

#[test]
fn a_stale_managed_path_shows_the_current_install() {
    for stale in ["/data/acp-registry-binaries/opencode/package/bin/opencode", r"C:\data\acp-registry-binaries\opencode-v2\opencode.exe"] {
        let row = entry(&external(), &[saved(ID, stale)]);
        assert_eq!(row.version, "2.7.0");
        let config = row.config.expect("a config");
        assert_eq!(config.command, OWN);
        assert_eq!(config.to_save_value()["command"], OWN);
        assert_eq!(entry(&managed(), &[saved(ID, stale)]).config.expect("a config").command, MANAGED);
    }
}
