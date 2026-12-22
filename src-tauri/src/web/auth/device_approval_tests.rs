use super::*;
use crate::web::auth::devices::approval_code_hash;
use crate::web::auth::registry::{Approval, DeviceRegistry};

fn device(id: &str, approval: Approval, access: Access, code: Option<&str>) -> Device {
    Device {
        id: id.into(),
        name: format!("{id} name"),
        platform: "web".into(),
        first_seen: 1,
        last_seen: 1,
        can_approve: access == Access::FullControl,
        access,
        approval,
        public_spki: format!("spki-{id}"),
        credential_hash: String::new(),
        revoked: false,
        approval_code_hash: code.map(approval_code_hash),
        origin: DeviceOrigin::Connect,
        legacy_device_id: None,
    }
}

fn auth_with(devices: Vec<Device>) -> (tempfile::TempDir, std::sync::Arc<RemoteAuth>) {
    let dir = tempfile::tempdir().unwrap();
    let mut registry = DeviceRegistry::load(dir.path()).unwrap();
    registry.devices = devices;
    registry.save(dir.path()).unwrap();
    let auth = RemoteAuth::shared(dir.path().to_path_buf()).unwrap();
    auth.refresh().unwrap();
    (dir, auth)
}

#[test]
fn approve_by_code_approves_the_one_device_showing_it() {
    let (_dir, auth) = auth_with(vec![
        device(
            "pending",
            Approval::Pending,
            Access::FullControl,
            Some("111111"),
        ),
        device(
            "asking",
            Approval::Approved,
            Access::ViewOnly,
            Some("222222"),
        ),
    ]);
    let pending = approve_device_by_code(&auth, "111111", None).unwrap();
    assert_eq!(pending.id, "pending");
    assert_eq!(pending.approval, DeviceApproval::Approved);
    assert_eq!(
        pending.access,
        DeviceAccess::FullControl,
        "a pending device keeps the access it asked for"
    );

    let asking = approve_device_by_code(&auth, "222222", None).unwrap();
    assert_eq!(asking.id, "asking");
    assert_eq!(
        asking.access,
        DeviceAccess::FullControl,
        "a request to make changes asks for full control"
    );
    assert!(!asking.changes_requested);
}

#[test]
fn approve_by_code_refuses_a_wrong_code_without_changing_anything() {
    let (_dir, auth) = auth_with(vec![device(
        "pending",
        Approval::Pending,
        Access::FullControl,
        Some("111111"),
    )]);
    for wrong in ["999999", "11111", "abcdef", ""] {
        let refused = approve_device_by_code(&auth, wrong, None).unwrap_err();
        assert_eq!(
            refused.code, DEVICE_APPROVAL_CODE_INVALID_CODE,
            "code {wrong:?}"
        );
    }
    assert_eq!(auth.device("pending").unwrap().approval, Approval::Pending);
}

#[test]
fn approve_by_code_refuses_an_ambiguous_code_without_changing_anything() {
    let (_dir, auth) = auth_with(vec![
        device(
            "first",
            Approval::Pending,
            Access::FullControl,
            Some("424242"),
        ),
        device(
            "second",
            Approval::Approved,
            Access::ViewOnly,
            Some("424242"),
        ),
    ]);
    let refused = approve_device_by_code(&auth, "424242", None).unwrap_err();
    assert_eq!(refused.code, DEVICE_APPROVAL_CODE_AMBIGUOUS_CODE);
    assert_eq!(auth.device("first").unwrap().approval, Approval::Pending);
    assert_eq!(auth.device("second").unwrap().access, Access::ViewOnly);
}

#[test]
fn approve_by_code_ignores_settled_and_revoked_devices() {
    let mut revoked = device(
        "revoked",
        Approval::Pending,
        Access::FullControl,
        Some("424242"),
    );
    revoked.revoked = true;
    let (_dir, auth) = auth_with(vec![
        revoked,
        device(
            "settled",
            Approval::Approved,
            Access::FullControl,
            Some("424242"),
        ),
        device(
            "waiting",
            Approval::Pending,
            Access::ViewOnly,
            Some("424242"),
        ),
    ]);
    let approved = approve_device_by_code(&auth, "424242", None).unwrap();
    assert_eq!(
        approved.id, "waiting",
        "only a device waiting for the owner can match"
    );
}

#[test]
fn the_setting_changes_live_and_persists() {
    let (dir, auth) = auth_with(vec![]);
    assert!(!auth.require_approval(), "approval is opt-in");
    assert!(auth.set_require_approval(true).unwrap());
    assert!(auth.require_approval());
    assert!(DeviceRegistry::load(dir.path()).unwrap().require_approval);
    assert!(!auth.set_require_approval(false).unwrap());
    assert!(!DeviceRegistry::load(dir.path()).unwrap().require_approval);
}

#[test]
fn only_a_ceiling_capped_account_device_the_owner_never_decided_about_upgrades() {
    let capped = device("capped", Approval::Approved, Access::ViewOnly, None);
    let capped_asking = device(
        "asking",
        Approval::Approved,
        Access::ViewOnly,
        Some("222222"),
    );
    let h2_request = device("h2", Approval::Approved, Access::ViewOnly, Some("111111"));
    let owner_set = device("owner-set", Approval::Approved, Access::ViewOnly, None);
    let mut revoked = device("revoked", Approval::Approved, Access::ViewOnly, None);
    revoked.revoked = true;
    let rejected = device("rejected", Approval::Rejected, Access::ViewOnly, None);
    let pending = device(
        "pending",
        Approval::Pending,
        Access::ViewOnly,
        Some("333333"),
    );
    let mut paired = device("paired", Approval::Approved, Access::ViewOnly, None);
    paired.origin = DeviceOrigin::Paired;
    let mut registry = DeviceRegistry {
        ceiling_capped_devices: [
            "capped", "asking", "revoked", "rejected", "pending", "paired",
        ]
        .into_iter()
        .map(String::from)
        .collect(),
        ..DeviceRegistry::default()
    };

    assert!(upgrades_to_full_access(
        &registry,
        &capped,
        &Access::FullControl
    ));
    assert!(upgrades_to_full_access(
        &registry,
        &capped_asking,
        &Access::FullControl
    ));
    assert!(
        !upgrades_to_full_access(&registry, &capped, &Access::ViewOnly),
        "the ceiling caps it"
    );
    for settled in [
        &h2_request,
        &owner_set,
        &revoked,
        &rejected,
        &pending,
        &paired,
    ] {
        assert!(
            !upgrades_to_full_access(&registry, settled, &Access::FullControl),
            "{}",
            settled.id
        );
    }
    registry.require_approval = true;
    assert!(!upgrades_to_full_access(
        &registry,
        &capped,
        &Access::FullControl
    ));
}

#[test]
fn every_owner_decision_settles_a_ceiling_capped_device() {
    let dir = tempfile::tempdir().unwrap();
    let ids = ["set-access", "approved", "declined", "rejected", "revoked"];
    let mut registry = DeviceRegistry::load(dir.path()).unwrap();
    registry.devices = ids
        .iter()
        .map(|id| device(id, Approval::Approved, Access::ViewOnly, Some("123456")))
        .collect();
    registry.ceiling_capped_devices = ids.iter().map(|id| id.to_string()).collect();
    registry.save(dir.path()).unwrap();
    registry
        .set_access(dir.path(), "set-access", Access::ViewOnly)
        .unwrap();
    registry
        .approve(dir.path(), "approved", Access::ViewOnly)
        .unwrap();
    registry
        .set_change_request(dir.path(), "declined", None)
        .unwrap();
    registry.reject(dir.path(), "rejected").unwrap();
    registry.revoke(dir.path(), "revoked").unwrap();
    assert!(DeviceRegistry::load(dir.path())
        .unwrap()
        .ceiling_capped_devices
        .is_empty());
}

#[test]
fn a_device_asking_to_make_changes_is_not_an_owner_decision() {
    let (dir, auth) = auth_with(vec![device(
        "phone",
        Approval::Approved,
        Access::ViewOnly,
        None,
    )]);
    auth.registry
        .write()
        .ceiling_capped_devices
        .push("phone".into());
    let issued = crate::web::auth::change_requests::request_device_changes(
        &auth,
        "phone",
        crate::web::host_policy::RemotePolicy::Unrestricted,
        Access::FullControl,
        1_700_000_000_000,
    )
    .unwrap();
    assert!(issued.fresh);
    assert_eq!(
        DeviceRegistry::load(dir.path())
            .unwrap()
            .ceiling_capped_devices,
        vec!["phone".to_string()]
    );
}
