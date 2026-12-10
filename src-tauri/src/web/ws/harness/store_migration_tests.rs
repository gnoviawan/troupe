//! End-to-end `/ws` harness tests for host-side `store_migrate_legacy_device`.

use super::carrier::Peer;
use super::wire::{request, Wire};
use super::*;
use crate::web::auth::registry::{Access, Approval};
use crate::web::store::{StorePolicy, WebStore};

const LEGACY_TOKEN: &str = "legacy-shared-secret";

fn make_signed_store_host(dir: &std::path::Path, with_web_auth: bool) -> (Host, Arc<WebStore>) {
    let store = Arc::new(
        WebStore::open(dir.join("store.json"), StorePolicy::default()).expect("open store"),
    );
    let mut host = Host::new(|_, _| {}).with_store(Arc::clone(&store));
    if with_web_auth {
        let gate = crate::web::auth::WebAuth::new(
            crate::web::auth::WebAuthToken::new(LEGACY_TOKEN).unwrap(),
        );
        gate.challenge_dir.set(dir.to_path_buf()).unwrap();
        host.state.web_auth = Some(Arc::new(gate));
    } else {
        host.state.connections = crate::web::connection_runtime::ConnectionRuntime::default()
            .with_remote_auth_dir(dir.to_path_buf());
    }
    (host, store)
}

async fn auth_signed_device(
    wire: &mut Peer,
    dir: &std::path::Path,
    device_id: &str,
    credential: &str,
    approval: Approval,
    access: Access,
) {
    let device = crate::web::auth::challenge::register_signed_test_device_with_access(
        dir,
        device_id,
        credential,
        approval,
        access,
    );
    let challenge = wire.wait_event("authChallenge").await;
    let payload = device.payload(&challenge["payload"]);
    let reply = request(wire, "auth-v2", "authenticate", payload).await;
    assert_eq!(reply["ok"], true, "v2 authenticate failed: {reply}");
}

#[tokio::test(start_paused = true)]
async fn approved_v2_socket_with_valid_legacy_token_migrates_all_keys_atomically_and_idempotently() {
    let dir = tempfile::tempdir().unwrap();
    let (host, _store) = make_signed_store_host(dir.path(), true);

    // Populate legacy device partition over a legacy v1 socket.
    let mut legacy = Peer::open(&host);
    legacy.wait_event("authChallenge").await;
    let auth_legacy = request(
        &mut legacy,
        "auth-v1",
        "authenticate",
        json!({
            "token": LEGACY_TOKEN,
            "protocolVersion": crate::web::ws::WS_PROTOCOL_VERSION,
            "deviceId": "legacy-browser-1",
            "clientInstanceId": "tab-old"
        }),
    )
    .await;
    assert_eq!(auth_legacy["ok"], true, "{auth_legacy}");

    for (id, key, value) in [
        ("w1", "device/legacy-browser-1/active-project", json!("proj-1")),
        ("w2", "device/legacy-browser-1/shell-layout", json!({ "sidebar": 210 })),
        ("w3", "device/legacy-browser-1/acp/sessions/index", json!(["s1"])),
        ("w4", "device/legacy-browser-1/acp/sessions/s1", json!({ "title": "Chat 1" })),
        ("w5", "device/legacy-browser-1/acp/sessions/migrated-v2", json!(true)),
        (
            "w6",
            "device/legacy-browser-1/acp/mention-recents/proj-1%00%2Fanywhere",
            json!(["README.md"]),
        ),
    ] {
        let w = request(&mut legacy, id, "store_write", json!({ "key": key, "value": value })).await;
        assert_eq!(w["ok"], true, "{w}");
    }

    // Open an approved v2 signed socket and pre-populate one destination key
    // to prove copy-without-overwrite.
    let mut v2 = Peer::open(&host);
    auth_signed_device(
        &mut v2,
        dir.path(),
        "v2-device-1",
        "v2-cred-1",
        Approval::Approved,
        Access::ViewOnly,
    )
    .await;
    let pre = request(
        &mut v2,
        "pre-w",
        "store_write",
        json!({ "key": "device/v2-device-1/shell-layout", "value": { "sidebar": 400 } }),
    )
    .await;
    assert_eq!(pre["ok"], true, "{pre}");

    // Wrong legacy token is refused and leaves destination untouched.
    let wrong_tok = request(
        &mut v2,
        "mig-bad-tok",
        "store_migrate_legacy_device",
        json!({ "legacyDeviceId": "legacy-browser-1", "legacyToken": "wrong-token" }),
    )
    .await;
    assert_eq!(wrong_tok["ok"], false);
    assert_eq!(wrong_tok["err"]["code"], json!("unauthorized"));
    let not_copied = request(
        &mut v2,
        "r-none",
        "store_read",
        json!({ "key": "device/v2-device-1/acp/sessions/index" }),
    )
    .await;
    assert_eq!(not_copied["payload"]["value"], json!(null));

    // Valid legacy token succeeds even on a view-only approved v2 socket.
    let migrated = request(
        &mut v2,
        "mig-ok",
        "store_migrate_legacy_device",
        json!({ "legacyDeviceId": "legacy-browser-1", "legacyToken": LEGACY_TOKEN }),
    )
    .await;
    assert_eq!(
        migrated,
        json!({
            "id": "mig-ok",
            "ok": true,
            "payload": {
                "done": true,
                "alreadyDone": false,
                "copied": 5,
                "skipped": 1
            }
        })
    );

    // Verify all copied keys and preserved existing v2 key.
    assert_eq!(
        request(&mut v2, "r1", "store_read", json!({ "key": "device/v2-device-1/acp/sessions/index" }))
            .await["payload"]["value"],
        json!(["s1"])
    );
    assert_eq!(
        request(&mut v2, "r2", "store_read", json!({ "key": "device/v2-device-1/acp/sessions/s1" }))
            .await["payload"]["value"],
        json!({ "title": "Chat 1" })
    );
    assert_eq!(
        request(&mut v2, "r3", "store_read", json!({ "key": "device/v2-device-1/acp/sessions/migrated-v2" }))
            .await["payload"]["value"],
        json!(true)
    );
    assert_eq!(
        request(
            &mut v2,
            "r4",
            "store_read",
            json!({ "key": "device/v2-device-1/acp/mention-recents/proj-1%00%2Fanywhere" })
        )
        .await["payload"]["value"],
        json!(["README.md"])
    );
    assert_eq!(
        request(&mut v2, "r5", "store_read", json!({ "key": "device/v2-device-1/shell-layout" }))
            .await["payload"]["value"],
        json!({ "sidebar": 400 })
    );

    // Delete a migrated key, then call migrate again: idempotent no-op, no resurrection.
    let deleted = request(
        &mut v2,
        "del1",
        "store_delete",
        json!({ "key": "device/v2-device-1/active-project" }),
    )
    .await;
    assert_eq!(deleted["payload"]["existed"], json!(true));

    let second = request(
        &mut v2,
        "mig-again",
        "store_migrate_legacy_device",
        json!({ "legacyDeviceId": "legacy-browser-1", "legacyToken": LEGACY_TOKEN }),
    )
    .await;
    assert_eq!(
        second,
        json!({
            "id": "mig-again",
            "ok": true,
            "payload": {
                "done": true,
                "alreadyDone": true,
                "copied": 0,
                "skipped": 0
            }
        })
    );
    assert_eq!(
        request(&mut v2, "r6", "store_read", json!({ "key": "device/v2-device-1/active-project" }))
            .await["payload"]["value"],
        json!(null)
    );
}

#[tokio::test(start_paused = true)]
async fn refuses_legacy_and_pending_sockets_for_store_migration() {
    let dir = tempfile::tempdir().unwrap();
    let (host, _store) = make_signed_store_host(dir.path(), true);

    // Legacy v1 socket cannot invoke store_migrate_legacy_device.
    let mut legacy = Peer::open(&host);
    legacy.wait_event("authChallenge").await;
    let auth_legacy = request(
        &mut legacy,
        "auth-v1",
        "authenticate",
        json!({
            "token": LEGACY_TOKEN,
            "protocolVersion": crate::web::ws::WS_PROTOCOL_VERSION,
            "deviceId": "legacy-browser-2",
            "clientInstanceId": "tab-1"
        }),
    )
    .await;
    assert_eq!(auth_legacy["ok"], true, "{auth_legacy}");
    let legacy_refused = request(
        &mut legacy,
        "mig-legacy",
        "store_migrate_legacy_device",
        json!({ "legacyDeviceId": "legacy-browser-2", "legacyToken": LEGACY_TOKEN }),
    )
    .await;
    assert_eq!(legacy_refused["ok"], false);
    assert_eq!(legacy_refused["err"]["code"], json!("AUTH_NOT_A_DEVICE"));

    // Pending v2 signed socket cannot invoke store_migrate_legacy_device.
    let mut pending = Peer::open(&host);
    auth_signed_device(
        &mut pending,
        dir.path(),
        "pending-v2-dev",
        "pending-cred",
        Approval::Pending,
        Access::FullControl,
    )
    .await;
    let pending_refused = request(
        &mut pending,
        "mig-pending",
        "store_migrate_legacy_device",
        json!({ "legacyDeviceId": "legacy-browser-2", "legacyToken": LEGACY_TOKEN }),
    )
    .await;
    assert_eq!(pending_refused["ok"], false);
    assert_eq!(pending_refused["err"]["code"], json!("DEVICE_PENDING"));
}

#[tokio::test(start_paused = true)]
async fn refuses_store_migration_when_host_has_no_legacy_token() {
    let dir = tempfile::tempdir().unwrap();
    let (host, _store) = make_signed_store_host(dir.path(), false);

    let mut v2 = Peer::open(&host);
    auth_signed_device(
        &mut v2,
        dir.path(),
        "v2-ungated",
        "v2-ungated-cred",
        Approval::Approved,
        Access::FullControl,
    )
    .await;

    let refused = request(
        &mut v2,
        "mig-no-gate",
        "store_migrate_legacy_device",
        json!({ "legacyDeviceId": "legacy-browser-3", "legacyToken": LEGACY_TOKEN }),
    )
    .await;
    assert_eq!(refused["ok"], false);
    assert_eq!(refused["err"]["code"], json!("unauthorized"));
}
