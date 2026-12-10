//! End-to-end `/ws` harness tests for host-side `store_migrate_legacy_device`.

use super::carrier::Peer;
use super::wire::{request, Wire};
use super::*;
use crate::web::auth::challenge::TestClientKey;
use crate::web::auth::principal::RemoteAuth;
use crate::web::auth::registry::{Access, Approval, DeviceRegistry};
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

async fn auth_legacy_v1(wire: &mut Peer, legacy_device_id: &str) {
    wire.wait_event("authChallenge").await;
    let reply = request(
        wire,
        "auth-v1",
        "authenticate",
        json!({
            "token": LEGACY_TOKEN,
            "protocolVersion": crate::web::ws::WS_PROTOCOL_VERSION,
            "deviceId": legacy_device_id,
            "clientInstanceId": "tab-old"
        }),
    )
    .await;
    assert_eq!(reply["ok"], true, "legacy v1 authenticate failed: {reply}");
}

async fn enroll_v2_with_legacy_token(
    wire: &mut Peer,
    key: &TestClientKey,
    legacy_device_id: Option<&str>,
) -> (String, String) {
    let challenge = wire.wait_event("authChallenge").await;
    let payload = key.payload(&challenge["payload"], "token", LEGACY_TOKEN, legacy_device_id);
    let reply = request(wire, "auth-enroll-v2", "authenticate", payload).await;
    assert_eq!(reply["ok"], true, "v2 legacy-token enrollment failed: {reply}");
    let device_id = reply["payload"]["device"]["id"]
        .as_str()
        .expect("enrolled device id")
        .to_string();
    let credential = reply["payload"]["credential"]
        .as_str()
        .expect("enrolled credential")
        .to_string();
    (device_id, credential)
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
async fn legacy_enrolled_v2_device_migrates_only_its_recorded_legacy_partition_and_is_idempotent() {
    let dir = tempfile::tempdir().unwrap();
    let (host, _store) = make_signed_store_host(dir.path(), true);

    // Seed legacy device X's partition over a legacy v1 socket.
    let mut legacy_x = Peer::open(&host);
    auth_legacy_v1(&mut legacy_x, "legacy-browser-x").await;
    for (id, key, value) in [
        ("w1", "device/legacy-browser-x/active-project", json!("proj-x")),
        ("w2", "device/legacy-browser-x/shell-layout", json!({ "sidebar": 210 })),
        ("w3", "device/legacy-browser-x/acp/sessions/index", json!(["s1"])),
        ("w4", "device/legacy-browser-x/acp/sessions/s1", json!({ "title": "Chat X" })),
        ("w5", "device/legacy-browser-x/acp/sessions/migrated-v2", json!(true)),
        (
            "w6",
            "device/legacy-browser-x/acp/mention-recents/proj-x%00%2Fanywhere",
            json!(["README.md"]),
        ),
    ] {
        let w = request(&mut legacy_x, id, "store_write", json!({ "key": key, "value": value })).await;
        assert_eq!(w["ok"], true, "{w}");
    }

    // Seed an unrelated legacy device Y's partition to prove device X never sees it.
    let mut legacy_y = Peer::open(&host);
    auth_legacy_v1(&mut legacy_y, "legacy-browser-y").await;
    let wy = request(
        &mut legacy_y,
        "wy1",
        "store_write",
        json!({ "key": "device/legacy-browser-y/acp/sessions/secret-y", "value": { "title": "Private Y" } }),
    )
    .await;
    assert_eq!(wy["ok"], true, "{wy}");

    // Enroll v2 device X on a socket presenting legacy-browser-x + legacy shared token.
    let key_x = TestClientKey::new();
    let mut v2_x = Peer::open(&host);
    let (v2_x_id, _cred_x) =
        enroll_v2_with_legacy_token(&mut v2_x, &key_x, Some("legacy-browser-x")).await;

    // Verify the server recorded legacy_device_id durably on the device record.
    let persisted = DeviceRegistry::load(dir.path()).unwrap();
    let recorded = persisted
        .devices
        .iter()
        .find(|d| d.id == v2_x_id)
        .expect("enrolled v2 device must be in registry");
    assert_eq!(recorded.legacy_device_id.as_deref(), Some("legacy-browser-x"));

    // Re-authenticating with the same key and a different deviceId must NOT
    // overwrite the device's server-recorded legacy_device_id.
    let mut v2_x_reauth = Peer::open(&host);
    let reauth_challenge = v2_x_reauth.wait_event("authChallenge").await;
    let reauth_payload = key_x.payload(
        &reauth_challenge["payload"],
        "token",
        LEGACY_TOKEN,
        Some("legacy-browser-y"),
    );
    let reauth_reply = request(&mut v2_x_reauth, "auth-re-x", "authenticate", reauth_payload).await;
    assert_eq!(reauth_reply["ok"], true, "{reauth_reply}");
    assert_eq!(reauth_reply["payload"]["device"]["id"], json!(v2_x_id));
    let persisted_after_reauth = DeviceRegistry::load(dir.path()).unwrap();
    let recorded_after = persisted_after_reauth
        .devices
        .iter()
        .find(|d| d.id == v2_x_id)
        .unwrap();
    assert_eq!(recorded_after.legacy_device_id.as_deref(), Some("legacy-browser-x"));

    // Pre-populate one v2 key to prove copy-without-overwrite.
    let pre = request(
        &mut v2_x,
        "pre-w",
        "store_write",
        json!({ "key": format!("device/{v2_x_id}/shell-layout"), "value": { "sidebar": 400 } }),
    )
    .await;
    assert_eq!(pre["ok"], true, "{pre}");

    // Wrong legacy token is refused and leaves destination untouched.
    let wrong_tok = request(
        &mut v2_x,
        "mig-bad-tok",
        "store_migrate_legacy_device",
        json!({ "legacyToken": "wrong-token" }),
    )
    .await;
    assert_eq!(wrong_tok["ok"], false);
    assert_eq!(wrong_tok["err"]["code"], json!("unauthorized"));
    let not_copied = request(
        &mut v2_x,
        "r-none",
        "store_read",
        json!({ "key": format!("device/{v2_x_id}/acp/sessions/index") }),
    )
    .await;
    assert_eq!(not_copied["payload"]["value"], json!(null));

    // Trying to pass a client-chosen legacyDeviceId is rejected (deny_unknown_fields).
    let client_supplied = request(
        &mut v2_x,
        "mig-forged",
        "store_migrate_legacy_device",
        json!({ "legacyDeviceId": "legacy-browser-y", "legacyToken": LEGACY_TOKEN }),
    )
    .await;
    assert_eq!(client_supplied["ok"], false);
    assert_eq!(client_supplied["err"]["code"], json!("VALIDATION_ERROR"));

    // Valid legacy token migrates ONLY X's server-recorded legacy partition.
    let migrated = request(
        &mut v2_x,
        "mig-ok",
        "store_migrate_legacy_device",
        json!({ "legacyToken": LEGACY_TOKEN }),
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

    // Verify all copied keys from X, preserved existing v2 key, and absence of Y's key.
    assert_eq!(
        request(&mut v2_x, "r1", "store_read", json!({ "key": format!("device/{v2_x_id}/acp/sessions/index") }))
            .await["payload"]["value"],
        json!(["s1"])
    );
    assert_eq!(
        request(&mut v2_x, "r2", "store_read", json!({ "key": format!("device/{v2_x_id}/acp/sessions/s1") }))
            .await["payload"]["value"],
        json!({ "title": "Chat X" })
    );
    assert_eq!(
        request(&mut v2_x, "r3", "store_read", json!({ "key": format!("device/{v2_x_id}/acp/sessions/migrated-v2") }))
            .await["payload"]["value"],
        json!(true)
    );
    assert_eq!(
        request(
            &mut v2_x,
            "r4",
            "store_read",
            json!({ "key": format!("device/{v2_x_id}/acp/mention-recents/proj-x%00%2Fanywhere") })
        )
        .await["payload"]["value"],
        json!(["README.md"])
    );
    assert_eq!(
        request(&mut v2_x, "r5", "store_read", json!({ "key": format!("device/{v2_x_id}/shell-layout") }))
            .await["payload"]["value"],
        json!({ "sidebar": 400 })
    );
    assert_eq!(
        request(&mut v2_x, "r-y", "store_read", json!({ "key": format!("device/{v2_x_id}/acp/sessions/secret-y") }))
            .await["payload"]["value"],
        json!(null)
    );

    // Delete a migrated key, then call migrate again: idempotent no-op, no resurrection.
    let deleted = request(
        &mut v2_x,
        "del1",
        "store_delete",
        json!({ "key": format!("device/{v2_x_id}/active-project") }),
    )
    .await;
    assert_eq!(deleted["payload"]["existed"], json!(true));

    let second = request(
        &mut v2_x,
        "mig-again",
        "store_migrate_legacy_device",
        json!({ "legacyToken": LEGACY_TOKEN }),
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
        request(&mut v2_x, "r6", "store_read", json!({ "key": format!("device/{v2_x_id}/active-project") }))
            .await["payload"]["value"],
        json!(null)
    );
}

#[tokio::test(start_paused = true)]
async fn second_v2_device_claiming_same_legacy_id_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let (host, _store) = make_signed_store_host(dir.path(), true);

    let mut legacy = Peer::open(&host);
    auth_legacy_v1(&mut legacy, "legacy-shared-id").await;
    let w = request(
        &mut legacy,
        "w1",
        "store_write",
        json!({ "key": "device/legacy-shared-id/active-project", "value": "proj-first" }),
    )
    .await;
    assert_eq!(w["ok"], true, "{w}");

    // First v2 device enrolls with legacy-shared-id and claims the partition.
    let key1 = TestClientKey::new();
    let mut v2_first = Peer::open(&host);
    let (v2_first_id, _) =
        enroll_v2_with_legacy_token(&mut v2_first, &key1, Some("legacy-shared-id")).await;
    let first_mig = request(
        &mut v2_first,
        "mig-1",
        "store_migrate_legacy_device",
        json!({ "legacyToken": LEGACY_TOKEN }),
    )
    .await;
    assert_eq!(
        first_mig,
        json!({
            "id": "mig-1",
            "ok": true,
            "payload": { "done": true, "alreadyDone": false, "copied": 1, "skipped": 0 }
        })
    );
    assert_eq!(
        request(&mut v2_first, "r1", "store_read", json!({ "key": format!("device/{v2_first_id}/active-project") }))
            .await["payload"]["value"],
        json!("proj-first")
    );

    // Second distinct v2 device enrolled with the same legacy-shared-id is refused.
    let key2 = TestClientKey::new();
    let mut v2_second = Peer::open(&host);
    let (v2_second_id, _) =
        enroll_v2_with_legacy_token(&mut v2_second, &key2, Some("legacy-shared-id")).await;
    assert_ne!(v2_first_id, v2_second_id);

    let second_mig = request(
        &mut v2_second,
        "mig-2",
        "store_migrate_legacy_device",
        json!({ "legacyToken": LEGACY_TOKEN }),
    )
    .await;
    assert_eq!(second_mig["ok"], false);
    assert_eq!(second_mig["err"]["code"], json!("STORE_LEGACY_ALREADY_CLAIMED"));

    // Second v2 device's partition remains completely untouched.
    assert_eq!(
        request(&mut v2_second, "r2", "store_read", json!({ "key": format!("device/{v2_second_id}/active-project") }))
            .await["payload"]["value"],
        json!(null)
    );
}

#[tokio::test(start_paused = true)]
async fn refuses_devices_without_recorded_legacy_id() {
    let dir = tempfile::tempdir().unwrap();
    let (host, _store) = make_signed_store_host(dir.path(), true);

    // 1. Paired device (no legacy_device_id) is refused with STORE_NO_LEGACY_DEVICE.
    let mut paired = Peer::open(&host);
    auth_signed_device(
        &mut paired,
        dir.path(),
        "paired-v2-dev",
        "paired-cred",
        Approval::Approved,
        Access::FullControl,
    )
    .await;
    let paired_refused = request(
        &mut paired,
        "mig-paired",
        "store_migrate_legacy_device",
        json!({ "legacyToken": LEGACY_TOKEN }),
    )
    .await;
    assert_eq!(paired_refused["ok"], false);
    assert_eq!(paired_refused["err"]["code"], json!("STORE_NO_LEGACY_DEVICE"));

    // 2. Legacy-enrolled device that omitted deviceId at enrollment has no recorded legacy id.
    let key = TestClientKey::new();
    let mut enrolled_without_id = Peer::open(&host);
    let (enrolled_id, _) = enroll_v2_with_legacy_token(&mut enrolled_without_id, &key, None).await;
    let persisted = DeviceRegistry::load(dir.path()).unwrap();
    let rec = persisted.devices.iter().find(|d| d.id == enrolled_id).unwrap();
    assert_eq!(rec.legacy_device_id, None);

    let no_id_refused = request(
        &mut enrolled_without_id,
        "mig-no-id",
        "store_migrate_legacy_device",
        json!({ "legacyToken": LEGACY_TOKEN }),
    )
    .await;
    assert_eq!(no_id_refused["ok"], false);
    assert_eq!(no_id_refused["err"]["code"], json!("STORE_NO_LEGACY_DEVICE"));
}

#[tokio::test(start_paused = true)]
async fn refuses_view_only_approved_device_for_store_migration() {
    let dir = tempfile::tempdir().unwrap();
    let (host, _store) = make_signed_store_host(dir.path(), true);

    // Seed legacy partition.
    let mut legacy = Peer::open(&host);
    auth_legacy_v1(&mut legacy, "legacy-vo").await;
    let w = request(
        &mut legacy,
        "w-vo",
        "store_write",
        json!({ "key": "device/legacy-vo/active-project", "value": "proj-vo" }),
    )
    .await;
    assert_eq!(w["ok"], true, "{w}");

    // Enroll a real legacy device so legacy_device_id is bound on disk.
    let key = TestClientKey::new();
    let mut enrolled = Peer::open(&host);
    let (v2_id, credential) =
        enroll_v2_with_legacy_token(&mut enrolled, &key, Some("legacy-vo")).await;

    // Downgrade the device to approved ViewOnly and refresh the shared RemoteAuth.
    let auth = RemoteAuth::shared(dir.path().to_path_buf()).unwrap();
    auth.approve(&v2_id, Access::ViewOnly).unwrap();

    // Reconnect with the enrolled credential -> socket is now approved ViewOnly.
    let mut view_only = Peer::open(&host);
    let challenge = view_only.wait_event("authChallenge").await;
    let payload = key.payload(&challenge["payload"], "credential", &credential, Some(&v2_id));
    let auth_reply = request(&mut view_only, "auth-vo", "authenticate", payload).await;
    assert_eq!(auth_reply["ok"], true, "{auth_reply}");
    assert_eq!(auth_reply["payload"]["device"]["access"], json!("view-only"));
    assert_eq!(auth_reply["payload"]["capabilities"]["write"], json!(false));

    // Migration is classified as a write and must be refused with forbidden.
    let refused = request(
        &mut view_only,
        "mig-vo",
        "store_migrate_legacy_device",
        json!({ "legacyToken": LEGACY_TOKEN }),
    )
    .await;
    assert_eq!(refused["ok"], false);
    assert_eq!(refused["err"]["code"], json!("forbidden"));

    // Destination partition stays untouched.
    assert_eq!(
        request(&mut view_only, "r-vo", "store_read", json!({ "key": format!("device/{v2_id}/active-project") }))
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
    auth_legacy_v1(&mut legacy, "legacy-browser-2").await;
    let legacy_refused = request(
        &mut legacy,
        "mig-legacy",
        "store_migrate_legacy_device",
        json!({ "legacyToken": LEGACY_TOKEN }),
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
        json!({ "legacyToken": LEGACY_TOKEN }),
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
        json!({ "legacyToken": LEGACY_TOKEN }),
    )
    .await;
    assert_eq!(refused["ok"], false);
    assert_eq!(refused["err"]["code"], json!("unauthorized"));
}
