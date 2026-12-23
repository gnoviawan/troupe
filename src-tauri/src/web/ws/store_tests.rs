use serde_json::{json, Value};

use super::write_value;
use crate::telemetry::catalog::{McpSource, TelemetryEvent};
use crate::web::mcp_registry::STORE_KEY;
use crate::web::store::{Precondition, StorePolicy, WebStore, WriteOutcome};
use crate::web::ws::ClientIdentity;

fn installs_counted() -> usize {
    let install = TelemetryEvent::McpInstalled {
        source: McpSource::Registry,
    };
    crate::telemetry::RECORDED
        .with_borrow(|events| events.iter().filter(|event| **event == install).count())
}

fn from_catalog(id: &str) -> Value {
    json!({ "id": id, "name": id, "command": "npx", "catalog": { "name": id } })
}

#[test]
fn a_catalog_server_is_counted_once_its_list_is_saved() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("store.json");
    let store = WebStore::open(file.clone(), StorePolicy::default()).unwrap();
    let client = ClientIdentity {
        device_id: "device".into(),
        client_instance_id: "tab".into(),
    };
    let mut revision = None;
    let mut save = |servers: Value| {
        let list = json!({ "_version": 1, "data": servers });
        let precondition = Precondition {
            base_revision: revision,
            ..Precondition::default()
        };
        let saved = write_value(&store, STORE_KEY, list, precondition, &client, 1);
        if let Ok(WriteOutcome::Shared { revision: next, .. }) = &saved {
            revision = Some(*next);
        }
        saved.is_ok()
    };

    assert!(save(
        json!([{ "id": "by-hand", "name": "Mine", "command": "mine" }])
    ));
    assert_eq!(installs_counted(), 0, "added by hand");

    assert!(save(json!([from_catalog("notes")])));
    assert_eq!(installs_counted(), 1);

    let mut turned_off = from_catalog("notes");
    turned_off["enabled"] = json!(false);
    assert!(save(json!([turned_off.clone()])));
    assert_eq!(installs_counted(), 1, "a change is not an install");

    // Replace the file with a folder so the atomic rename fails.
    std::fs::remove_file(&file).unwrap();
    std::fs::create_dir(&file).unwrap();
    assert!(!save(json!([turned_off, from_catalog("files")])));
    assert_eq!(installs_counted(), 1, "the save failed");
}
