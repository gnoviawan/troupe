use super::*;
use crate::web::auth::{challenge::register_signed_test_device, registry::{Access, Approval}};

fn issue(sessions: &Sessions, dir: &std::path::Path, id: &str, approval: Approval) -> Result<serde_json::Value, &'static str> {
    let device = register_signed_test_device(dir, id, &format!("test-credential-{id}"), approval);
    let mut challenge = sessions.challenge(dir.to_path_buf()).unwrap();
    challenge["carrier"] = serde_json::json!("http");
    let mut payload = device.payload(&challenge);
    payload["nonce"] = challenge["nonce"].clone();
    sessions.issue(&payload)
}

#[test]
fn approved_session_rechecks_live_revocation_and_isolates_devices() {
    let dir = tempfile::tempdir().unwrap();
    let auth = RemoteAuth::shared(dir.path().into()).unwrap();
    let sessions = Sessions::default();
    let first = issue(&sessions, dir.path(), "first", Approval::Approved).unwrap();
    let second = issue(&sessions, dir.path(), "second", Approval::Approved).unwrap();
    let token = first["session"].as_str().unwrap();
    assert_eq!(sessions.resolve(token).unwrap().id, "first");
    auth.revoke("first").unwrap();
    assert_eq!(sessions.resolve(token).unwrap_err(), "DEVICE_REVOKED");
    assert_eq!(sessions.resolve(second["session"].as_str().unwrap()).unwrap().id, "second");
}

#[test]
fn pending_cannot_issue_and_expired_session_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let sessions = Sessions::default();
    assert_eq!(issue(&sessions, dir.path(), "pending", Approval::Pending).unwrap_err(), "DEVICE_PENDING");
    let before = now();
    let session = issue(&sessions, dir.path(), "approved", Approval::Approved).unwrap();
    let after = now();
    let expiry = session["expiresAt"].as_u64().unwrap();
    assert!(expiry >= before + 300_000 && expiry <= after + 300_000);
    let token = session["session"].as_str().unwrap();
    assert_eq!(sessions.resolve_at(token, expiry - 1).unwrap().id, "approved");
    assert_eq!(sessions.resolve_at(token, expiry).unwrap_err(), "AUTH_EXPIRED");
}

#[test]
fn view_only_access_is_live_and_nonce_is_single_use() {
    let dir = tempfile::tempdir().unwrap();
    let auth = RemoteAuth::shared(dir.path().into()).unwrap();
    let sessions = Sessions::default();
    let session = issue(&sessions, dir.path(), "viewer", Approval::Approved).unwrap();
    auth.approve("viewer", Access::ViewOnly).unwrap();
    assert_eq!(sessions.resolve(session["session"].as_str().unwrap()).unwrap().access, Access::ViewOnly);
    let challenge = sessions.challenge(dir.path().into()).unwrap();
    let payload = serde_json::json!({"nonce":challenge["nonce"],"deviceId":"viewer"});
    assert_eq!(sessions.issue(&payload).unwrap_err(), "AUTH_INVALID_SECRET");
    assert_eq!(sessions.issue(&payload).unwrap_err(), "AUTH_INVALID_SECRET");
}

#[test]
fn successful_signed_exchange_consumes_nonce() {
    let dir = tempfile::tempdir().unwrap();
    let sessions = Sessions::default();
    sessions.challenge(dir.path().into()).unwrap();
    let device = register_signed_test_device(dir.path(), "device", "credential", Approval::Approved);
    let mut challenge = sessions.challenge(dir.path().into()).unwrap();
    challenge["carrier"] = serde_json::json!("http");
    let mut payload = device.payload(&challenge);
    payload["nonce"] = challenge["nonce"].clone();
    assert!(sessions.issue(&payload).is_ok());
    assert_eq!(sessions.issue(&payload).unwrap_err(), "AUTH_REPLAY");
}

#[test]
fn one_peer_cannot_exhaust_global_challenge_capacity() {
    let dir = tempfile::tempdir().unwrap();
    let sessions = Sessions::default();
    for _ in 0..100 { sessions.challenge_for(dir.path().into(), "192.0.2.1".parse().unwrap()).unwrap(); }
    assert!(issue(&sessions, dir.path(), "legitimate", Approval::Approved).is_ok());
}

#[test]
fn persisted_legacy_bearer_is_protected_from_file_reads() {
    let dir = tempfile::tempdir().unwrap();
    super::super::resolve(Some(crate::web::config::BindMode::All), None, dir.path()).unwrap();
    assert!(crate::web::host_secrets::exposed(&dir.path().join("web-auth-token")));
}

#[test]
fn forged_and_expired_stateless_challenges_are_refused() {
    let sessions = Sessions::default();
    let dir = tempfile::tempdir().unwrap();
    let challenge = sessions.challenge(dir.path().into()).unwrap();
    let mut bytes = B64.decode(challenge["nonce"].as_str().unwrap()).unwrap();
    bytes[0] ^= 1;
    assert_eq!(sessions.issue(&serde_json::json!({"nonce":B64.encode(&bytes)})).unwrap_err(), "AUTH_INVALID_SIGNATURE");
    bytes[16..24].copy_from_slice(&0u64.to_be_bytes());
    let tag = ring::hmac::sign(&sessions.secret, &bytes[..24]);
    bytes[24..].copy_from_slice(tag.as_ref());
    assert_eq!(sessions.issue(&serde_json::json!({"nonce":B64.encode(&bytes)})).unwrap_err(), "AUTH_EXPIRED");
}


#[test]
fn expired_session_is_still_expired_after_pruning() {
    let dir = tempfile::tempdir().unwrap();
    let sessions = Sessions::default();
    let session = issue(&sessions, dir.path(), "expiring", Approval::Approved).unwrap();
    let token = session["session"].as_str().unwrap().to_owned();
    {
        let mut live = sessions.sessions.lock();
        let entry = live.iter_mut().find(|entry| entry.bearer == token).unwrap();
        entry.expires_at = now().saturating_sub(1);
    }

    assert_eq!(sessions.resolve(&token).unwrap_err(), "AUTH_EXPIRED");
    issue(&sessions, dir.path(), "pruner", Approval::Approved).unwrap();
    assert_eq!(sessions.resolve(&token).unwrap_err(), "AUTH_EXPIRED");
}

#[test]
fn drop_device_invalidates_even_a_live_approved_session() {
    let dir = tempfile::tempdir().unwrap();
    let sessions = Sessions::default();
    let session = issue(&sessions, dir.path(), "dropped", Approval::Approved).unwrap();
    let token = session["session"].as_str().unwrap();
    assert_eq!(sessions.resolve(token).unwrap().id, "dropped");
    sessions.drop_device("dropped");
    assert_eq!(sessions.resolve(token).unwrap_err(), "UNAUTHORIZED");
}
