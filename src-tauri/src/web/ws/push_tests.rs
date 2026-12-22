use super::*;
use super::tests::{test_env, test_outbound};
use crate::web::auth::{principal::{DevicePrincipal, RemoteAuth}, registry::{Access, Approval, Device, DeviceOrigin}};

fn approved_phone(dir: &tempfile::TempDir) -> Arc<RemoteAuth> {
    let auth = RemoteAuth::shared(dir.path().into()).unwrap();
    auth.registry.write().upsert(dir.path(), Device { id: "phone".into(), name: "Phone".into(), platform: "web".into(), first_seen: 1, last_seen: 1, access: Access::ViewOnly, approval: Approval::Approved, public_spki: "public".into(), credential_hash: "hash".into(), revoked: false, can_approve: false, approval_code_hash: None, origin: DeviceOrigin::Paired, legacy_device_id: None }).unwrap();
    auth
}

fn push_env(dir: &std::path::Path, principal: DevicePrincipal) -> HandlerEnv {
    let relay = Arc::new(WsRelaySink::new());
    let acp = Arc::new(AcpManager::new(vec![]));
    let registry = Arc::new(ProjectRegistry::new());
    let (tx, _rx) = test_outbound();
    let subs = Arc::new(Subscriptions::default());
    let mut env = test_env(&acp, &relay, &registry, &tx, &subs);
    env.remote_auth_dir = Some(dir.into());
    env.principal.set(principal).unwrap();
    env
}

fn subscribe_payload() -> Value {
    json!({"subscription":{"endpoint":"https://8.8.8.8/push","keys":{"p256dh":"BGsX0fLhLEJH-Lzm5WOkQPJ3A32BLeszoPShOUXYmMKWT-NC4v4af5uO5-tKfA-eFivOM1drMV7Oy7ZAaDe_UfU","auth":"AAAAAAAAAAAAAAAAAAAAAA"}},"origin":"https://phone.example","hideContent":true})
}

#[tokio::test]
async fn p1b_config_persisted_key_and_pending_refusal() {
    let dir = tempfile::tempdir().unwrap();
    let auth = RemoteAuth::shared(dir.path().into()).unwrap();
    auth.registry.write().upsert(dir.path(), Device { id: "phone".into(), name: "Phone".into(), platform: "web".into(), first_seen: 1, last_seen: 1, access: Access::ViewOnly, approval: Approval::Approved, public_spki: "public".into(), credential_hash: "hash".into(), revoked: false, can_approve: false, approval_code_hash: None, origin: DeviceOrigin::Paired, legacy_device_id: None }).unwrap();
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

#[tokio::test]
async fn p1b_legacy_and_host_local_principals_are_refused_for_all_push_methods() {
    let dir = tempfile::tempdir().unwrap();
    let _auth = approved_phone(&dir);
    for principal in [
        DevicePrincipal::Legacy { device_id: "phone".into() },
        DevicePrincipal::HostLocal { device_id: "phone".into() },
    ] {
        let env = push_env(dir.path(), principal);
        for (request, payload) in [
            ("push.config", json!({})),
            ("push.subscribe", subscribe_payload()),
            ("push.unsubscribe", json!({"id":"subscription"})),
        ] {
            let reply = super::push::handle_push(request.into(), request, &payload, &env).await;
            assert!(!reply.ok, "{request}");
            assert_eq!(reply.err.as_ref().unwrap().code, "AUTH_NOT_A_DEVICE", "{request}");
        }
    }
}

#[tokio::test]
async fn p1b_signed_device_can_config_subscribe_and_unsubscribe() {
    let dir = tempfile::tempdir().unwrap();
    let _auth = approved_phone(&dir);
    let env = push_env(dir.path(), DevicePrincipal::Device { device_id: "phone".into(), access: Access::ViewOnly, approval: Approval::Approved });
    let config = super::push::handle_push("config".into(), "push.config", &json!({}), &env).await;
    assert!(config.ok, "{config:?}");
    let subscribe = super::push::handle_push("subscribe".into(), "push.subscribe", &subscribe_payload(), &env).await;
    assert!(subscribe.ok, "{subscribe:?}");
    let id = subscribe.payload.as_ref().unwrap()["id"].as_str().unwrap().to_string();
    let unsubscribe = super::push::handle_push("unsubscribe".into(), "push.unsubscribe", &json!({"id":id}), &env).await;
    assert!(unsubscribe.ok, "{unsubscribe:?}");
}
