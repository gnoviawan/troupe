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
        can_approve: None,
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
        r#"[{"id":"device-public","name":"Device device-public","platform":"test","firstSeen":1,"lastSeen":2,"access":"full-control","approval":"approved","revoked":false,"canApprove":true},{"id":"device-compat","name":"Device device-compat","platform":"test","firstSeen":1,"lastSeen":2,"access":"view-only","approval":"approved","revoked":false,"origin":"compat","compat":true,"requiresTokenRotation":true}]"#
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
    assert_eq!(reject_device(&auth, "device-reject").unwrap(), RejectOutcome::Rejected);
    assert_eq!(reject_device(&auth, "device-reject").unwrap(), RejectOutcome::Rejected);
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
    let refused = set_device_access_and_wake(&auth, None, "device-compat", Access::ViewOnly, None).unwrap_err();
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

#[test]
fn wake_close_reconnects_a_socket_that_already_holds_the_new_access() {
    let (_dir, auth) = auth_with(vec![
        device("device-approved", Access::FullControl, Approval::Approved, None),
        device("device-gone", Access::FullControl, Approval::Approved, None),
    ]);
    // A socket that authenticated with full control after the approval but
    // before the access-change wake reconnects; it was not revoked.
    let fresh = DevicePrincipal::Device {
        device_id: "device-approved".into(),
        access: Access::FullControl,
        approval: Approval::Approved,
    };
    assert_eq!(
        device_wake_close(Some(&auth), Some(&fresh)),
        (DEVICE_ACCESS_CHANGED_CLOSE_CODE, DEVICE_ACCESS_CHANGED_REASON),
    );
    auth.revoke("device-gone").unwrap();
    let gone = DevicePrincipal::Device {
        device_id: "device-gone".into(),
        access: Access::FullControl,
        approval: Approval::Approved,
    };
    assert_eq!(
        device_wake_close(Some(&auth), Some(&gone)),
        (4001, crate::web::auth::principal::DEVICE_REVOKED_CODE),
    );
    let legacy = DevicePrincipal::Legacy { device_id: "device-approved".into() };
    assert_eq!(
        device_wake_close(Some(&auth), Some(&legacy)),
        (4001, crate::web::auth::principal::DEVICE_REVOKED_CODE),
    );
}

#[test]
fn a_socket_that_read_the_request_before_a_decline_sees_it_moved() {
    let (_dir, auth) = auth_with(vec![connect_viewer("slate", Some("482913"))]);
    let seen = auth.device("slate").unwrap();
    assert!(!change_request_moved(&auth, &seen));
    reject_device(&auth, "slate").unwrap();
    assert!(change_request_moved(&auth, &seen));
    // A row read after the decline matches and is left alone.
    assert!(!change_request_moved(&auth, &auth.device("slate").unwrap()));
}

fn connect_viewer(id: &str, code: Option<&str>) -> Device {
    Device {
        origin: DeviceOrigin::Connect,
        ..device(id, Access::ViewOnly, Approval::Approved, code)
    }
}

#[test]
fn change_request_shows_in_the_public_projection_only_for_approved_view_only_rows() {
    let open = connect_viewer("open", Some("482913"));
    assert!(open.changes_requested());
    assert!(open.awaits_owner());
    assert!(public_device(&open).changes_requested);

    let full = Device { access: Access::FullControl, ..connect_viewer("full", Some("482913")) };
    assert!(!full.changes_requested());
    let revoked = Device { revoked: true, ..connect_viewer("revoked", Some("482913")) };
    assert!(!revoked.changes_requested());
    let settled = connect_viewer("settled", None);
    assert!(!settled.changes_requested());
    assert!(!public_device(&settled).changes_requested);
    let pending = device("pending", Access::ViewOnly, Approval::Pending, Some("123456"));
    assert!(!pending.changes_requested());
    assert!(pending.awaits_owner());
}

#[test]
fn approving_a_change_request_needs_its_code_and_grants_full_control() {
    let (dir, auth) = auth_with(vec![connect_viewer("phone", Some("482913"))]);
    assert_eq!(
        approve_device(&auth, "phone", "000000", Access::FullControl),
        Err(ManagementError {
            code: DEVICE_APPROVAL_CODE_INVALID_CODE,
            message: DEVICE_APPROVAL_CODE_INVALID_MESSAGE,
        })
    );
    let approved = approve_device(&auth, "phone", "482913", Access::FullControl).unwrap();
    assert_eq!(approved.access, troupe_protocol::ws::DeviceAccess::FullControl);
    assert!(approved.can_approve, "an unset preference follows the new full-control access");
    assert!(!approved.changes_requested);
    let memory = assert_memory_matches_disk(&auth, &dir, "phone");
    assert_eq!(memory.approval, Approval::Approved);
    assert!(memory.approval_code_hash.is_none());
    // The request is settled: a second approval has nothing to approve.
    assert_eq!(
        approve_device(&auth, "phone", "482913", Access::FullControl).map(|_| ()),
        Err(ManagementError { code: DEVICE_NOT_PENDING_CODE, message: DEVICE_NOT_PENDING_MESSAGE })
    );
}

#[test]
fn operator_approval_of_a_change_request_defaults_to_full_control() {
    let (dir, auth) = auth_with(vec![connect_viewer("laptop", Some("482913"))]);
    let approved = approve_device_as_operator(&auth, "laptop", None).unwrap();
    assert_eq!(approved.access, troupe_protocol::ws::DeviceAccess::FullControl);
    assert!(approved.can_approve);
    let memory = assert_memory_matches_disk(&auth, &dir, "laptop");
    assert!(memory.approval_code_hash.is_none());
}

#[test]
fn denying_a_change_request_keeps_the_device_view_only_and_usable() {
    let (dir, auth) = auth_with(vec![connect_viewer("tablet", Some("482913"))]);
    let socket = tokio_util::sync::CancellationToken::new();
    let _registration =
        auth.register_device_cancellation("tablet-socket".into(), "tablet".into(), socket.clone());
    // The outcome is decided under the registry lock and carries the new row
    // the callers announce with `device.approved`.
    match reject_device(&auth, "tablet").unwrap() {
        RejectOutcome::ChangesDeclined(public) => {
            assert_eq!(public.id, "tablet");
            assert_eq!(public.access, troupe_protocol::ws::DeviceAccess::ViewOnly);
            assert!(!public.changes_requested);
        }
        other => panic!("expected a declined change request, got {other:?}"),
    }
    let memory = assert_memory_matches_disk(&auth, &dir, "tablet");
    assert_eq!(memory.approval, Approval::Approved);
    assert_eq!(memory.access, Access::ViewOnly);
    assert!(!memory.revoked);
    assert!(memory.approval_code_hash.is_none());
    assert!(matches!(auth.live_state("tablet"), crate::web::auth::principal::LiveDeviceState::Approved));
    // The requester's socket is woken to reconnect, not told it was revoked.
    assert!(socket.is_cancelled());
    let principal = DevicePrincipal::Device {
        device_id: "tablet".into(),
        access: Access::ViewOnly,
        approval: Approval::Approved,
    };
    assert_eq!(
        device_wake_close(Some(&auth), Some(&principal)),
        (DEVICE_ACCESS_CHANGED_CLOSE_CODE, DEVICE_ACCESS_CHANGED_REASON),
    );
    // With nothing left to deny, a second reject is refused like any approved device.
    assert_eq!(
        reject_device(&auth, "tablet"),
        Err(ManagementError { code: DEVICE_NOT_PENDING_CODE, message: DEVICE_NOT_PENDING_MESSAGE })
    );
}

#[test]
fn a_view_only_connect_device_can_ask_again_with_a_fresh_code() {
    use crate::web::host_policy::RemotePolicy;
    let (dir, auth) = auth_with(vec![
        connect_viewer("asker", None),
        device("paired-viewer", Access::ViewOnly, Approval::Approved, None),
        Device { access: Access::FullControl, ..connect_viewer("already-full", None) },
    ]);
    let now = crate::web::auth::change_requests::now_ms();
    let ask = |id: &str, policy| request_device_changes(&auth, id, policy, Access::FullControl, now);
    let issued = ask("asker", RemotePolicy::Unrestricted).unwrap();
    assert!(issued.fresh);
    let (public, code) = (issued.device, issued.approval_code);
    assert!(public.changes_requested);
    assert_eq!(code.len(), 6);
    assert!(code.bytes().all(|b| b.is_ascii_digit()));
    let memory = assert_memory_matches_disk(&auth, &dir, "asker");
    assert_eq!(memory.approval_code_hash.as_deref(), Some(approval_code_hash(&code).as_str()));

    // Asking again keeps the open request's code (see change_requests_tests).
    let again = ask("asker", RemotePolicy::Unrestricted).unwrap();
    assert!(!again.fresh);
    assert_eq!(again.approval_code, code);

    let not_allowed = Err(ManagementError {
        code: DEVICE_CHANGES_NOT_ALLOWED_CODE,
        message: DEVICE_CHANGES_NOT_ALLOWED_MESSAGE,
    });
    assert_eq!(ask("paired-viewer", RemotePolicy::Unrestricted).map(|_| ()), not_allowed);
    assert_eq!(ask("already-full", RemotePolicy::Unrestricted).map(|_| ()), not_allowed);
    assert_eq!(ask("asker", RemotePolicy::ViewOnly).map(|_| ()).unwrap_err().code, REMOTE_POLICY_VIEW_ONLY_CODE);
    assert_eq!(ask("missing", RemotePolicy::Unrestricted).map(|_| ()).unwrap_err().code, DEVICE_NOT_FOUND_CODE);
}

#[test]
fn change_requests_share_the_pending_device_limit() {
    use crate::web::auth::pairing::MAX_PENDING_DEVICES;
    use crate::web::host_policy::RemotePolicy;
    let mut devices: Vec<Device> = (0..MAX_PENDING_DEVICES)
        .map(|i| {
            if i % 2 == 0 {
                connect_viewer(&format!("open-{i}"), Some("111111"))
            } else {
                device(&format!("pending-{i}"), Access::ViewOnly, Approval::Pending, Some("222222"))
            }
        })
        .collect();
    devices.push(connect_viewer("late", None));
    let (_dir, auth) = auth_with(devices);
    let now = crate::web::auth::change_requests::now_ms();
    assert_eq!(
        request_device_changes(&auth, "late", RemotePolicy::Unrestricted, Access::FullControl, now).map(|_| ()),
        Err(ManagementError { code: DEVICE_PENDING_LIMIT_CODE, message: DEVICE_PENDING_LIMIT_MESSAGE })
    );
    // A device that already holds a slot may renew its own code.
    assert!(request_device_changes(&auth, "open-0", RemotePolicy::Unrestricted, Access::FullControl, now).is_ok());
}

#[test]
fn an_access_change_settles_an_open_change_request() {
    let (dir, auth) = auth_with(vec![connect_viewer("switched", Some("482913"))]);
    set_device_access_with_policy(&auth, "switched", Access::FullControl, crate::web::host_policy::RemotePolicy::Unrestricted)
        .unwrap();
    set_device_access_with_policy(&auth, "switched", Access::ViewOnly, crate::web::host_policy::RemotePolicy::Unrestricted)
        .unwrap();
    let memory = assert_memory_matches_disk(&auth, &dir, "switched");
    assert!(memory.approval_code_hash.is_none());
    assert!(!memory.changes_requested());
}

#[test]
fn restore_brings_a_revoked_device_back_view_only_and_persists() {
    let (dir, auth) = auth_with(vec![device("device-restore", Access::FullControl, Approval::Approved, None)]);
    revoke_device(&auth, "device-restore").unwrap();
    assert_eq!(auth.live_state("device-restore"), crate::web::auth::principal::LiveDeviceState::Revoked);
    let restored = restore_device(&auth, "device-restore").unwrap();
    assert!(!restored.revoked);
    assert_eq!(restored.access, troupe_protocol::ws::DeviceAccess::ViewOnly);
    assert_eq!(auth.live_state("device-restore"), crate::web::auth::principal::LiveDeviceState::Approved);
    let disk = assert_memory_matches_disk(&auth, &dir, "device-restore");
    assert!(!disk.revoked);
    assert_eq!(disk.access, Access::ViewOnly);
}

#[test]
fn restore_refuses_active_compat_and_unknown_devices() {
    let mut compat = device("device-compat", Access::ViewOnly, Approval::Approved, None);
    compat.origin = DeviceOrigin::Compat;
    compat.revoked = true;
    let (_dir, auth) = auth_with(vec![
        device("device-active", Access::ViewOnly, Approval::Approved, None),
        compat,
    ]);
    assert_eq!(restore_device(&auth, "device-active").unwrap_err().code, DEVICE_NOT_REVOKED_CODE);
    assert_eq!(restore_device(&auth, "device-compat").unwrap_err().code, DEVICE_RESTORE_COMPAT_UNSUPPORTED_CODE);
    assert!(auth.device("device-compat").unwrap().revoked);
    assert_eq!(restore_device(&auth, "missing").unwrap_err().code, DEVICE_NOT_FOUND_CODE);
}

#[test]
fn restore_refuses_a_revoked_pending_or_rejected_device() {
    let mut pending = device("device-pending", Access::ViewOnly, Approval::Pending, Some("123456"));
    pending.revoked = true;
    let mut rejected = device("device-rejected", Access::ViewOnly, Approval::Rejected, None);
    rejected.revoked = true;
    let (_dir, auth) = auth_with(vec![pending, rejected]);
    let refusal = restore_device(&auth, "device-pending").unwrap_err();
    assert_eq!(refusal.code, DEVICE_NOT_APPROVED_CODE);
    assert_eq!(refusal.message, DEVICE_RESTORE_NOT_APPROVED_MESSAGE);
    assert_eq!(restore_device(&auth, "device-rejected").unwrap_err().code, DEVICE_NOT_APPROVED_CODE);
    assert!(auth.device("device-pending").unwrap().revoked);
    assert!(auth.device("device-rejected").unwrap().revoked);
}

#[test]
fn forget_deletes_only_removed_or_rejected_devices() {
    let mut rejected = device("device-rejected", Access::ViewOnly, Approval::Rejected, None);
    rejected.public_spki = "rejected-public-key".into();
    let (dir, auth) = auth_with(vec![
        device("device-active", Access::FullControl, Approval::Approved, None),
        {
            let mut revoked = device("device-revoked", Access::FullControl, Approval::Approved, None);
            revoked.public_spki = "revoked-public-key".into();
            revoked
        },
        rejected,
    ]);
    assert_eq!(forget_device(&auth, "device-active").unwrap_err().code, DEVICE_NOT_REMOVED_CODE);
    revoke_device(&auth, "device-revoked").unwrap();
    forget_device(&auth, "device-revoked").unwrap();
    forget_device(&auth, "device-rejected").unwrap();
    assert!(auth.device("device-revoked").is_none());
    assert!(auth.device("device-rejected").is_none());
    // A forgotten id is never treated as live.
    assert_eq!(auth.live_state("device-revoked"), crate::web::auth::principal::LiveDeviceState::Revoked);
    let disk = DeviceRegistry::load(dir.path()).unwrap();
    let ids: Vec<String> = disk.devices.into_iter().map(|d| d.id).collect();
    assert_eq!(ids, vec!["device-active".to_string()]);
    assert_eq!(
        disk.forgotten_keys,
        vec!["revoked-public-key".to_string(), "rejected-public-key".to_string()]
    );
    assert_eq!(forget_device(&auth, "device-revoked").unwrap_err().code, DEVICE_NOT_FOUND_CODE);
}

#[test]
fn a_forgotten_device_cannot_enroll_itself_again() {
    use crate::web::auth::pairing::Error as PairingError;
    use crate::web::host_policy::RemotePolicy;

    let mut connect = device("device-connect", Access::FullControl, Approval::Approved, None);
    connect.public_spki = "connect-public-key".into();
    connect.origin = DeviceOrigin::Connect;
    let mut legacy = device("device-legacy", Access::FullControl, Approval::Approved, None);
    legacy.public_spki = "legacy-public-key".into();
    legacy.origin = DeviceOrigin::LegacyEnrolled;
    let mut compat = device("device-compat", Access::FullControl, Approval::Approved, None);
    compat.public_spki = String::new();
    compat.origin = DeviceOrigin::Compat;
    // Approval is off (the default), so before the tombstone a deleted key
    // re-enrolled at once with full control.
    let (dir, auth) = auth_with(vec![connect, legacy, compat]);
    for id in ["device-connect", "device-legacy", "device-compat"] {
        revoke_device(&auth, id).unwrap();
        forget_device(&auth, id).unwrap();
    }

    let connect_again = auth.enroll_connect_device(
        "connect-public-key",
        Some("Laptop"),
        Some("windows"),
        Access::FullControl,
        10,
        RemotePolicy::Unrestricted,
    );
    assert_eq!(connect_again.err(), Some(PairingError::Revoked));
    let legacy_again = auth.enroll_legacy_device(
        "legacy-public-key",
        None,
        None,
        None,
        Access::FullControl,
        10,
        RemotePolicy::Unrestricted,
    );
    assert_eq!(legacy_again.err(), Some(PairingError::Revoked));
    let compat_again = auth.enroll_compat_device("device-compat", Access::FullControl, 10, RemotePolicy::Unrestricted);
    assert_eq!(compat_again.err(), Some(PairingError::Revoked));

    assert!(list_devices(&auth).is_empty());
    let disk = DeviceRegistry::load(dir.path()).unwrap();
    assert!(disk.devices.is_empty());
    assert_eq!(disk.forgotten_compat_ids, vec!["device-compat".to_string()]);
}

#[test]
fn revoking_names_the_device_and_a_second_revoke_says_already_revoked() {
    let mut connect = device("device-win", Access::FullControl, Approval::Approved, None);
    connect.origin = DeviceOrigin::Connect;
    connect.platform = "windows".into();
    let (dir, auth) = auth_with(vec![connect]);
    let before = auth.device("device-win").unwrap();
    assert_eq!(
        revoke_log_line(&before, false),
        "Remote device revoked id=device-win origin=connect platform=windows"
    );
    assert_eq!(revoke_device(&auth, "device-win"), Ok(()));
    assert!(persisted_device(&dir, "device-win").revoked);
    assert_eq!(revoke_device(&auth, "device-win"), Ok(()));
    assert!(persisted_device(&dir, "device-win").revoked);
    assert_eq!(
        revoke_log_line(&auth.device("device-win").unwrap(), true),
        "Remote device already revoked id=device-win origin=connect platform=windows"
    );
    assert_eq!(revoke_device(&auth, "device-missing").unwrap_err().code, DEVICE_NOT_FOUND_CODE);
}

#[test]
fn approve_capability_matrix_uses_the_live_registry_and_principal_kind() {
    let mut view_stored_on = device("device-view", Access::ViewOnly, Approval::Approved, None);
    view_stored_on.can_approve = Some(true);
    let mut revoked = device("device-revoked", Access::FullControl, Approval::Approved, None);
    revoked.revoked = true;
    let (_dir, auth) = auth_with(vec![
        device("device-full", Access::FullControl, Approval::Approved, None),
        view_stored_on,
        device("device-pending", Access::FullControl, Approval::Pending, Some("123456")),
        revoked,
    ]);
    let principal = |id: &str| {
        let device = auth.device(id).unwrap();
        DevicePrincipal::Device {
            device_id: device.id,
            access: device.access,
            approval: device.approval,
        }
    };

    assert_eq!(ensure_can_approve(&principal("device-full"), &auth), Ok(()));
    assert_eq!(
        ensure_can_approve(&DevicePrincipal::HostLocal { device_id: "host".into() }, &auth),
        Ok(())
    );
    assert_eq!(
        ensure_can_approve(&DevicePrincipal::Legacy { device_id: "legacy".into() }, &auth),
        Ok(())
    );
    for (id, code) in [
        ("device-view", APPROVE_NOT_ALLOWED_CODE),
        ("device-pending", crate::web::auth::principal::DEVICE_PENDING_CODE),
        ("device-revoked", crate::web::auth::principal::DEVICE_REVOKED_CODE),
    ] {
        assert_eq!(ensure_can_approve(&principal(id), &auth).unwrap_err().code, code, "{id}");
    }

    auth.registry
        .write()
        .set_can_approve(auth.dir(), "device-full", false)
        .unwrap();
    assert_eq!(
        ensure_can_approve(&principal("device-full"), &auth).unwrap_err(),
        ManagementError {
            code: APPROVE_NOT_ALLOWED_CODE,
            message: APPROVE_NOT_ALLOWED_MESSAGE,
        }
    );
}

#[test]
fn set_can_approve_persists_projects_and_refuses_immutable_or_ineligible_rows() {
    let mut revoked = device("device-revoked", Access::FullControl, Approval::Approved, None);
    revoked.revoked = true;
    let (dir, auth) = auth_with(vec![
        device("device-full", Access::FullControl, Approval::Approved, None),
        device("device-view", Access::ViewOnly, Approval::Approved, None),
        device("device-pending", Access::FullControl, Approval::Pending, Some("123456")),
        revoked,
        {
            let mut compat = device("device-compat", Access::FullControl, Approval::Approved, None);
            compat.origin = DeviceOrigin::Compat;
            compat
        },
    ]);

    let off = set_device_can_approve(&auth, "device-full", false).unwrap();
    assert!(!off.can_approve);
    assert_eq!(assert_memory_matches_disk(&auth, &dir, "device-full").can_approve, Some(false));
    let on = set_device_can_approve(&auth, "device-full", true).unwrap();
    assert!(on.can_approve);
    assert_eq!(assert_memory_matches_disk(&auth, &dir, "device-full").can_approve, Some(true));

    // The owner can prepare the preference on a view-only row, but the wire
    // projection stays false until the row is also full-control.
    let view = set_device_can_approve(&auth, "device-view", true).unwrap();
    assert!(!view.can_approve);
    let stored_view = assert_memory_matches_disk(&auth, &dir, "device-view");
    assert_eq!(stored_view.can_approve, Some(true));
    assert!(!stored_view.may_approve());

    for (id, code) in [
        ("host-local", DEVICE_HOST_LOCAL_IMMUTABLE_CODE),
        ("device-compat", DEVICE_ACCESS_COMPAT_UNSUPPORTED_CODE),
        ("device-pending", DEVICE_NOT_APPROVED_CODE),
        ("device-revoked", crate::web::auth::principal::DEVICE_REVOKED_CODE),
        ("missing", DEVICE_NOT_FOUND_CODE),
    ] {
        assert_eq!(set_device_can_approve(&auth, id, false).unwrap_err().code, code, "{id}");
    }
}

#[test]
fn promoting_a_view_only_device_to_full_control_defaults_approving_on() {
    let (_dir, auth) = auth_with(vec![
        device("promote-view", Access::ViewOnly, Approval::Approved, None),
        device("promote-pending", Access::ViewOnly, Approval::Pending, Some("123456")),
        device("stay-off", Access::FullControl, Approval::Approved, None),
    ]);
    assert!(auth.device("promote-view").unwrap().can_approve.is_none());
    assert!(!auth.device("promote-view").unwrap().may_approve());
    let raised = set_device_access(&auth, "promote-view", Access::FullControl).unwrap();
    assert!(raised.can_approve);
    assert!(auth.device("promote-view").unwrap().may_approve());
    assert!(auth.device("promote-view").unwrap().can_approve.is_none(), "promotion leaves an unset preference unset");

    let approved = approve_device(&auth, "promote-pending", "123456", Access::FullControl).unwrap();
    assert!(approved.can_approve);
    assert!(auth.device("promote-pending").unwrap().may_approve());

    // Already full control: an explicit off is a real preference and stays off.
    set_device_can_approve(&auth, "stay-off", false).unwrap();
    let again = set_device_access(&auth, "stay-off", Access::FullControl).unwrap();
    assert!(!again.can_approve);

    let mut held = device("held-off", Access::ViewOnly, Approval::Approved, None);
    held.can_approve = Some(false);
    let (_dir, held_auth) = auth_with(vec![held]);
    let promoted = set_device_access(&held_auth, "held-off", Access::FullControl).unwrap();
    assert!(!promoted.can_approve, "an explicit off survives promotion");
    assert_eq!(held_auth.device("held-off").unwrap().can_approve, Some(false));
}

#[test]
fn a_device_that_may_not_approve_hands_out_no_approving() {
    let by = |id: &str| DevicePrincipal::Device {
        device_id: id.into(),
        access: Access::FullControl,
        approval: Approval::Approved,
    };
    let mut off = device("off", Access::FullControl, Approval::Approved, None);
    off.can_approve = Some(false);
    let mut once_on = device("once-on", Access::ViewOnly, Approval::Approved, None);
    once_on.can_approve = Some(true);
    let (dir, auth) = auth_with(vec![
        off,
        once_on,
        device("on", Access::FullControl, Approval::Approved, None),
        device("viewer", Access::ViewOnly, Approval::Approved, None),
        device("kept", Access::ViewOnly, Approval::Approved, None),
        device("pending", Access::ViewOnly, Approval::Pending, Some("123456")),
        device("pending-view", Access::FullControl, Approval::Pending, Some("654321")),
    ]);
    let open = crate::web::host_policy::RemotePolicy::Unrestricted;
    let promote = |by: Option<&DevicePrincipal>, id: &str| {
        set_device_access_by(&auth, by, id, Access::FullControl, open).unwrap()
    };

    for id in ["viewer", "once-on"] {
        assert!(!promote(Some(&by("off")), id).can_approve, "{id}");
        assert_eq!(assert_memory_matches_disk(&auth, &dir, id).can_approve, Some(false), "{id}");
    }
    // A code it does not have saves nothing.
    approve_device_by(&auth, Some(&by("off")), "pending", "000000", Access::FullControl).unwrap_err();
    assert_eq!(auth.device("pending").unwrap().can_approve, None);
    approve_device_by(&auth, Some(&by("off")), "pending", "123456", Access::FullControl).unwrap();
    assert_eq!(auth.device("pending").unwrap().can_approve, Some(false));
    // View-only cannot approve, so the owner's later promotion decides.
    approve_device_by(&auth, Some(&by("off")), "pending-view", "654321", Access::ViewOnly).unwrap();
    assert_eq!(auth.device("pending-view").unwrap().can_approve, None);

    // An approving device and the host see no change; a full-control device
    // that approves already keeps it.
    assert!(promote(Some(&by("on")), "kept").can_approve);
    assert_eq!(auth.device("kept").unwrap().can_approve, None);
    assert!(promote(Some(&by("off")), "on").can_approve);
    assert!(promote(None, "pending-view").can_approve);
}
