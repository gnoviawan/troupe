//! `devices.request_changes` at the handler: the connection's write ceiling
//! (the host-wide "Let my devices make changes" switch) gates the request.

use super::*;
use super::tests::{test_env, test_outbound};
use crate::web::auth::{principal::{DevicePrincipal, RemoteAuth}, registry::{Access, Approval, Device, DeviceOrigin}};

fn env_for_phone(dir: &tempfile::TempDir, ceiling: Access) -> (HandlerEnv, Arc<RemoteAuth>) {
    let auth = RemoteAuth::shared(dir.path().into()).unwrap();
    auth.registry.write().upsert(dir.path(), Device { id: "phone".into(), name: "Phone".into(), platform: "ios".into(), first_seen: 1, last_seen: 1, access: Access::ViewOnly, approval: Approval::Approved, public_spki: "public".into(), credential_hash: "hash".into(), revoked: false, can_approve: false, approval_code_hash: None, origin: DeviceOrigin::Connect, legacy_device_id: None }).unwrap();
    let relay = Arc::new(WsRelaySink::new());
    let acp = Arc::new(AcpManager::new(vec![]));
    let registry = Arc::new(ProjectRegistry::new());
    let (tx, _rx) = test_outbound();
    let subs = Arc::new(Subscriptions::default());
    let mut env = test_env(&acp, &relay, &registry, &tx, &subs);
    env.remote_auth_dir = Some(dir.path().into());
    env.connect_access_ceiling = ceiling;
    env.principal.set(DevicePrincipal::Device { device_id: "phone".into(), access: Access::ViewOnly, approval: Approval::Approved }).unwrap();
    (env, auth)
}

#[tokio::test]
async fn a_view_only_host_refuses_the_request_with_a_code_clients_explain() {
    let dir = tempfile::tempdir().unwrap();
    let (env, auth) = env_for_phone(&dir, Access::ViewOnly);
    let reply = super::devices::handle_devices_request_changes("ask".into(), &json!({}), &env).await;
    assert!(!reply.ok);
    assert_eq!(serde_json::to_value(reply).unwrap()["err"]["code"], "DEVICE_CHANGES_HOST_VIEW_ONLY");
    assert!(!auth.device("phone").unwrap().changes_requested());
}

#[tokio::test]
async fn a_host_that_allows_changes_keeps_one_code_per_open_request() {
    let dir = tempfile::tempdir().unwrap();
    let (env, auth) = env_for_phone(&dir, Access::FullControl);
    let first = super::devices::handle_devices_request_changes("ask".into(), &json!({}), &env).await;
    assert!(first.ok);
    let code = first.payload.clone().unwrap()["approvalCode"].as_str().unwrap().to_string();
    assert!(auth.device("phone").unwrap().changes_requested());
    let again = super::devices::handle_devices_request_changes("again".into(), &json!({}), &env).await;
    assert_eq!(again.payload.unwrap()["approvalCode"], code.as_str());
}
