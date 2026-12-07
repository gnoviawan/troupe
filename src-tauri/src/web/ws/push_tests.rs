use super::*;
use super::tests::{test_env, test_outbound};
use crate::web::auth::{principal::{DevicePrincipal, RemoteAuth}, registry::{Access, Approval, Device, DeviceOrigin}};
#[tokio::test]
async fn p1b_config_persisted_key_and_pending_refusal() {
    let dir = tempfile::tempdir().unwrap();
    let auth = RemoteAuth::shared(dir.path().into()).unwrap();
    auth.registry.write().upsert(dir.path(), Device { id: "phone".into(), name: "Phone".into(), platform: "web".into(), first_seen: 1, last_seen: 1, access: Access::ViewOnly, approval: Approval::Approved, public_spki: "public".into(), credential_hash: "hash".into(), revoked: false, approval_code_hash: None, origin: DeviceOrigin::Paired }).unwrap();
    let key = crate::web::push::vapid::VapidKey::load_or_create(dir.path(), "mailto:operator@example.com").unwrap().public_key();
    let relay = Arc::new(WsRelaySink::new());
    let acp = Arc::new(AcpManager::new(vec![]));
    let registry = Arc::new(ProjectRegistry::new());
    let (tx, _rx) = test_outbound();
    let subs = Arc::new(Subscriptions::default());
    let mut env = test_env(&acp, &relay, &registry, &tx, &subs);
    env.remote_auth_dir = Some(dir.path().into());
    env.principal.set(DevicePrincipal::Device { device_id: "phone".into(), access: Access::ViewOnly, approval: Approval::Approved }).unwrap();
    let reply = super::push::handle_push("config".into(), "push.config", &json!({}), &env).await;
    assert!(reply.ok);
    assert_eq!(reply.payload.unwrap(), json!({"publicKey":key, "supported":true}));
    auth.registry.write().devices[0].approval = Approval::Pending;
    let reply = super::push::handle_push("pending".into(), "push.config", &json!({}), &env).await;
    assert!(!reply.ok);
    assert_eq!(serde_json::to_value(reply).unwrap()["err"]["code"], "DEVICE_PENDING");
}
