use super::*;
use crate::web::auth::principal::DevicePrincipal;
use crate::web::auth::registry::{Access, Approval, Credential, Device, DeviceOrigin, DeviceRegistry};

fn device(id: &str, access: Access, approval: Approval, code: Option<&str>) -> Device {
    Device {
        id: id.into(),
        name: format!("Device {id}"),
        platform: "test".into(),
        first_seen: 1,
        last_seen: 2,
        access,
        approval,
        public_spki: "device-public-key".into(),
        credential_hash: Credential::generate().unwrap().hash(),
        revoked: false,
        approval_code_hash: code.map(approval_code_hash),
        origin: DeviceOrigin::Paired,
        legacy_device_id: None,
    }
}

fn auth_with(devices: Vec<Device>) -> (tempfile::TempDir, std::sync::Arc<RemoteAuth>) {
    let dir = tempfile::tempdir().unwrap();
    let mut registry = DeviceRegistry::load(dir.path()).unwrap();
    registry.devices = devices;
    registry.save(dir.path()).unwrap();
    let auth = RemoteAuth::shared(dir.path().to_path_buf()).unwrap();
    (dir, auth)
}

fn persisted_device(dir: &tempfile::TempDir, device_id: &str) -> Device {
    DeviceRegistry::load(dir.path())
        .unwrap()
        .devices
        .into_iter()
        .find(|device| device.id == device_id)
        .unwrap()
}

fn assert_memory_matches_disk(auth: &RemoteAuth, dir: &tempfile::TempDir, device_id: &str) -> Device {
    let memory = auth.device(device_id).unwrap();
    let disk = persisted_device(dir, device_id);
    assert_eq!(
        serde_json::to_value(&memory).unwrap(),
        serde_json::to_value(&disk).unwrap()
    );
    memory
}

#[test]
fn approve_post_rename_sync_failure_reconciles_memory_and_disk() {
    let (dir, auth) = auth_with(vec![device(
        "device-approve-fault",
        Access::ViewOnly,
        Approval::Pending,
        Some("123456"),
    )]);
    crate::web::auth::persistence::fail_next_directory_sync();
    let approved = approve_device(&auth, "device-approve-fault", "123456", Access::FullControl).unwrap();
    assert_eq!(approved.approval, troupe_protocol::ws::DeviceApproval::Approved);
    let memory = assert_memory_matches_disk(&auth, &dir, "device-approve-fault");
    assert_eq!(memory.approval, Approval::Approved);
    assert_eq!(memory.access, Access::FullControl);
    assert!(memory.approval_code_hash.is_none());
}

#[test]
fn reject_post_rename_sync_failure_reconciles_memory_and_disk() {
    let (dir, auth) = auth_with(vec![device(
        "device-reject-fault",
        Access::FullControl,
        Approval::Pending,
        Some("123456"),
    )]);
    crate::web::auth::persistence::fail_next_directory_sync();
    reject_device(&auth, "device-reject-fault").unwrap();
    let memory = assert_memory_matches_disk(&auth, &dir, "device-reject-fault");
    assert_eq!(memory.approval, Approval::Rejected);
    assert!(memory.approval_code_hash.is_none());
}

#[test]
fn public_projection_contains_origin_flags_and_no_key_or_hash_literals() {
    let mut compat = device(
        "device-compat",
        Access::ViewOnly,
        Approval::Approved,
        None,
    );
    compat.origin = DeviceOrigin::Compat;
    let (_dir, auth) = auth_with(vec![
        device(
            "device-public",
            Access::FullControl,
            Approval::Approved,
            Some("123456"),
        ),
        compat,
    ]);
    let json = serde_json::to_string(&list_devices(&auth)).unwrap();
    assert_eq!(
        json,
        r#"[{"id":"device-public","name":"Device device-public","platform":"test","firstSeen":1,"lastSeen":2,"access":"full-control","approval":"approved","revoked":false},{"id":"device-compat","name":"Device device-compat","platform":"test","firstSeen":1,"lastSeen":2,"access":"view-only","approval":"approved","revoked":false,"origin":"compat","compat":true,"requiresTokenRotation":true}]"#
    );
    for secret in ["publicSpki", "credentialHash", "approvalCodeHash", "device-public-key"] {
        assert!(!json.contains(secret), "{json}");
    }
}

#[test]
fn existing_registry_json_without_approval_hash_still_loads() {
    let dir = tempfile::tempdir().unwrap();
    let mut registry = DeviceRegistry::load(dir.path()).unwrap();
    registry.devices = vec![device(
        "legacy-device",
        Access::FullControl,
        Approval::Approved,
        None,
    )];
    registry.save(dir.path()).unwrap();
    let raw = std::fs::read_to_string(dir.path().join("remote/devices.json")).unwrap();
    assert!(!raw.contains("approvalCodeHash"), "{raw}");
    let registry = DeviceRegistry::load(dir.path()).unwrap();
    assert_eq!(registry.devices.len(), 1);
    assert!(registry.devices[0].approval_code_hash.is_none());
}

#[test]
fn approve_requires_the_literal_pairing_code_and_clears_it() {
    let (_dir, auth) = auth_with(vec![device(
        "device-pending",
        Access::ViewOnly,
        Approval::Pending,
        Some("123456"),
    )]);
    assert_eq!(
        approve_device(&auth, "device-pending", "654321", Access::FullControl).unwrap_err(),
        ManagementError {
            code: DEVICE_APPROVAL_CODE_INVALID_CODE,
            message: DEVICE_APPROVAL_CODE_INVALID_MESSAGE,
        }
    );
    let approved = approve_device(&auth, "device-pending", "123456", Access::FullControl).unwrap();
    assert_eq!(approved.id, "device-pending");
    assert_eq!(approved.approval, troupe_protocol::ws::DeviceApproval::Approved);
    assert_eq!(approved.access, troupe_protocol::ws::DeviceAccess::FullControl);
    let stored = auth.device("device-pending").unwrap();
    assert!(stored.approval_code_hash.is_none());
    assert_eq!(
        approve_device(&auth, "device-pending", "123456", Access::FullControl).unwrap_err().code,
        DEVICE_NOT_PENDING_CODE
    );
}

#[test]
fn reject_is_permanent_and_authentication_state_is_rejected() {
    let (_approved_dir, approved_auth) = auth_with(vec![device(
        "device-approved",
        Access::FullControl,
        Approval::Approved,
        None,
    )]);
    assert_eq!(
        reject_device(&approved_auth, "device-approved").unwrap_err().code,
        DEVICE_NOT_PENDING_CODE
    );
    let (_dir, auth) = auth_with(vec![device(
        "device-reject",
        Access::FullControl,
        Approval::Pending,
        Some("123456"),
    )]);
    reject_device(&auth, "device-reject").unwrap();
    reject_device(&auth, "device-reject").unwrap();
    assert_eq!(auth.live_state("device-reject"), crate::web::auth::principal::LiveDeviceState::Rejected);
    assert!(auth.device("device-reject").unwrap().approval_code_hash.is_none());
    assert_eq!(
        approve_device(&auth, "device-reject", "123456", Access::FullControl).unwrap_err().code,
        DEVICE_NOT_PENDING_CODE
    );
}

#[test]
fn manager_permission_matrix_uses_live_registry_state() {
    let full = device("device-full", Access::FullControl, Approval::Approved, None);
    let view = device("device-view", Access::ViewOnly, Approval::Approved, None);
    let pending = device("device-pending", Access::FullControl, Approval::Pending, Some("123456"));
    let (_dir, auth) = auth_with(vec![full, view, pending]);
    let principal = |id: &str| {
        let device = auth.device(id).unwrap();
        DevicePrincipal::Device {
            device_id: device.id,
            access: device.access,
            approval: device.approval,
        }
    };
    assert_eq!(ensure_manager(&DevicePrincipal::HostLocal { device_id: "host".into() }, &auth), Ok(()));
    assert_eq!(ensure_manager(&principal("device-full"), &auth), Ok(()));
    for id in ["device-view", "device-pending"] {
        assert_ne!(ensure_manager(&principal(id), &auth), Ok(()), "{id}");
    }
    auth.revoke("device-full").unwrap();
    assert_eq!(
        ensure_manager(&principal("device-full"), &auth).unwrap_err().code,
        crate::web::auth::principal::DEVICE_REVOKED_CODE
    );
    assert_eq!(
        ensure_manager(&DevicePrincipal::Legacy { device_id: "legacy".into() }, &auth).unwrap_err().code,
        DEVICE_MANAGEMENT_FORBIDDEN_CODE
    );
}

#[test]
fn set_access_switches_an_approved_device_both_ways_and_persists() {
    use crate::web::host_policy::RemotePolicy;
    let (dir, auth) = auth_with(vec![device("device-access", Access::ViewOnly, Approval::Approved, None)]);
    let upgraded =
        set_device_access_with_policy(&auth, "device-access", Access::FullControl, RemotePolicy::Unrestricted).unwrap();
    assert_eq!(upgraded.access, troupe_protocol::ws::DeviceAccess::FullControl);
    assert_eq!(upgraded.approval, troupe_protocol::ws::DeviceApproval::Approved);
    assert_eq!(assert_memory_matches_disk(&auth, &dir, "device-access").access, Access::FullControl);
    let downgraded =
        set_device_access_with_policy(&auth, "device-access", Access::ViewOnly, RemotePolicy::Unrestricted).unwrap();
    assert_eq!(downgraded.access, troupe_protocol::ws::DeviceAccess::ViewOnly);
    let memory = assert_memory_matches_disk(&auth, &dir, "device-access");
    assert_eq!(memory.access, Access::ViewOnly);
    assert_eq!(memory.approval, Approval::Approved);
    assert!(!memory.revoked);
}

#[test]
fn set_access_refuses_pending_rejected_revoked_and_unknown_devices() {
    use crate::web::host_policy::RemotePolicy;
    let mut revoked = device("device-revoked", Access::ViewOnly, Approval::Approved, None);
    revoked.revoked = true;
    let (_dir, auth) = auth_with(vec![
        device("device-pending", Access::ViewOnly, Approval::Pending, Some("123456")),
        device("device-rejected", Access::ViewOnly, Approval::Rejected, None),
        revoked,
    ]);
    let refuse = |id: &str| {
        set_device_access_with_policy(&auth, id, Access::FullControl, RemotePolicy::Unrestricted)
            .unwrap_err()
            .code
    };
    assert_eq!(refuse("device-pending"), DEVICE_NOT_APPROVED_CODE);
    assert_eq!(refuse("device-rejected"), DEVICE_NOT_APPROVED_CODE);
    assert_eq!(refuse("device-revoked"), crate::web::auth::principal::DEVICE_REVOKED_CODE);
    assert_eq!(refuse("device-missing"), DEVICE_NOT_FOUND_CODE);
    assert_eq!(auth.device("device-pending").unwrap().access, Access::ViewOnly);
    assert_eq!(auth.device("device-rejected").unwrap().access, Access::ViewOnly);
    assert_eq!(auth.device("device-revoked").unwrap().access, Access::ViewOnly);
}

#[test]
fn set_access_refuses_full_control_under_view_only_policy_but_allows_view_only() {
    use crate::web::host_policy::{RemotePolicy, ADMIN_VIEW_ONLY_MESSAGE};
    let (_dir, auth) = auth_with(vec![
        device("device-capped", Access::ViewOnly, Approval::Approved, None),
        device("device-full", Access::FullControl, Approval::Approved, None),
    ]);
    for policy in [RemotePolicy::ViewOnly, RemotePolicy::Off] {
        let refused =
            set_device_access_with_policy(&auth, "device-capped", Access::FullControl, policy).unwrap_err();
        assert_eq!(refused.code, REMOTE_POLICY_VIEW_ONLY_CODE);
        assert_eq!(refused.message, ADMIN_VIEW_ONLY_MESSAGE);
    }
    assert_eq!(auth.device("device-capped").unwrap().access, Access::ViewOnly);
    let lowered =
        set_device_access_with_policy(&auth, "device-full", Access::ViewOnly, RemotePolicy::ViewOnly).unwrap();
    assert_eq!(lowered.access, troupe_protocol::ws::DeviceAccess::ViewOnly);
}

#[test]
fn access_change_marks_live_approved_sockets_for_reconnect_only() {
    use crate::web::host_policy::RemotePolicy;
    let (_dir, auth) = auth_with(vec![
        device("device-live", Access::ViewOnly, Approval::Approved, None),
        device("device-waiting", Access::ViewOnly, Approval::Pending, Some("123456")),
    ]);
    // Unchanged access: the socket stays.
    assert!(!device_access_changed(&auth, "device-live", &Access::ViewOnly, &Approval::Approved));
    set_device_access_with_policy(&auth, "device-live", Access::FullControl, RemotePolicy::Unrestricted).unwrap();
    // A socket that authenticated as view-only must reconnect to gain full control.
    assert!(device_access_changed(&auth, "device-live", &Access::ViewOnly, &Approval::Approved));
    assert!(!device_access_changed(&auth, "device-live", &Access::FullControl, &Approval::Approved));
    // Pending sockets and unknown devices are left to the approval watchdog.
    assert!(!device_access_changed(&auth, "device-waiting", &Access::FullControl, &Approval::Pending));
    assert!(!device_access_changed(&auth, "device-missing", &Access::FullControl, &Approval::Approved));
    assert_ne!(DEVICE_ACCESS_CHANGED_CLOSE_CODE, 4001);
}

#[test]
fn set_access_refuses_compat_devices_without_touching_the_registry() {
    use crate::web::host_policy::RemotePolicy;
    let mut compat = device("device-compat", Access::FullControl, Approval::Approved, None);
    compat.origin = DeviceOrigin::Compat;
    let (dir, auth) = auth_with(vec![compat]);
    let refused =
        set_device_access_with_policy(&auth, "device-compat", Access::ViewOnly, RemotePolicy::Unrestricted).unwrap_err();
    assert_eq!(refused.code, DEVICE_ACCESS_COMPAT_UNSUPPORTED_CODE);
    assert_eq!(refused.message, DEVICE_ACCESS_COMPAT_UNSUPPORTED_MESSAGE);
    assert_eq!(assert_memory_matches_disk(&auth, &dir, "device-compat").access, Access::FullControl);
    // The wake wrapper refuses too, so no live socket is woken.
    let refused = set_device_access_and_wake(&auth, "device-compat", Access::ViewOnly, None).unwrap_err();
    assert_eq!(refused.code, DEVICE_ACCESS_COMPAT_UNSUPPORTED_CODE);
    assert_eq!(auth.device("device-compat").unwrap().access, Access::FullControl);
}

#[test]
fn watchdog_close_picks_revoked_reconnect_or_none_for_a_signed_socket() {
    use crate::web::host_policy::RemotePolicy;
    let (_dir, auth) = auth_with(vec![
        device("device-watched", Access::FullControl, Approval::Approved, None),
        device("device-gone", Access::FullControl, Approval::Approved, None),
    ]);
    // Unchanged access and approval: the socket keeps running.
    assert_eq!(device_watch_close(&auth, "device-watched", &Access::FullControl, &Approval::Approved), None);
    // An access change alone asks for the 1012 reconnect close, which the
    // pending-request watchdog tick must send too, not only the idle tick.
    set_device_access_with_policy(&auth, "device-watched", Access::ViewOnly, RemotePolicy::Unrestricted).unwrap();
    assert_eq!(
        device_watch_close(&auth, "device-watched", &Access::FullControl, &Approval::Approved),
        Some((DEVICE_ACCESS_CHANGED_CLOSE_CODE, DEVICE_ACCESS_CHANGED_REASON)),
    );
    assert_eq!(device_watch_close(&auth, "device-watched", &Access::ViewOnly, &Approval::Approved), None);
    // Revocation wins over an access difference and keeps the 4001 close.
    auth.revoke("device-gone").unwrap();
    assert_eq!(
        device_watch_close(&auth, "device-gone", &Access::ViewOnly, &Approval::Approved),
        Some((4001, crate::web::auth::principal::DEVICE_REVOKED_CODE)),
    );
}
