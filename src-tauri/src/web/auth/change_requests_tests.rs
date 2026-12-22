use super::*;
use crate::web::auth::devices::{reject_device, set_device_access_with_policy, RejectOutcome};
use crate::web::auth::registry::{Credential, Device, DeviceRegistry};
use crate::web::host_policy::RemotePolicy;

fn connect_viewer(id: &str) -> Device {
    Device {
        id: id.into(),
        name: format!("Phone {id}"),
        platform: "ios".into(),
        first_seen: 1,
        last_seen: 2,
        access: Access::ViewOnly,
        approval: Approval::Approved,
        public_spki: "device-public-key".into(),
        credential_hash: Credential::generate().unwrap().hash(),
        revoked: false,
        can_approve: false,
        approval_code_hash: None,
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
    (dir, auth)
}

fn ask(auth: &RemoteAuth, id: &str, now: u64) -> Result<ChangeRequestIssued, ManagementError> {
    request_device_changes(auth, id, RemotePolicy::Unrestricted, Access::FullControl, now)
}

fn registry_file(dir: &tempfile::TempDir) -> Vec<u8> {
    std::fs::read(dir.path().join("remote").join("devices.json")).unwrap()
}

#[test]
fn asking_again_hands_back_the_open_code_without_a_write() {
    let (dir, auth) = auth_with(vec![connect_viewer("phone")]);
    let t0 = 1_700_000_000_000;
    let first = ask(&auth, "phone", t0).unwrap();
    assert!(first.fresh);
    let on_disk = registry_file(&dir);

    // A reconnect or a reload asks again while the owner compares the code.
    let again = ask(&auth, "phone", t0 + 30_000).unwrap();
    assert!(!again.fresh, "a renewal inside the window must not tell managers again");
    assert_eq!(again.approval_code, first.approval_code);
    assert_eq!(registry_file(&dir), on_disk, "a renewal must not rewrite the registry");
    assert_eq!(
        auth.device("phone").unwrap().approval_code_hash.as_deref(),
        Some(crate::web::auth::devices::approval_code_hash(&first.approval_code).as_str())
    );

    // Past the reuse window the request gets a new code.
    let later = ask(&auth, "phone", t0 + CHANGE_CODE_REUSE_MS).unwrap();
    assert!(later.fresh);
    assert_eq!(
        auth.device("phone").unwrap().approval_code_hash.as_deref(),
        Some(crate::web::auth::devices::approval_code_hash(&later.approval_code).as_str())
    );
}

#[test]
fn a_new_code_is_rate_limited_per_device() {
    let (_dir, auth) = auth_with(vec![connect_viewer("phone"), connect_viewer("tablet")]);
    let t0 = 1_700_000_000_000;
    ask(&auth, "phone", t0).unwrap();
    // An access change settles the open request; asking at once is too soon.
    set_device_access_with_policy(&auth, "phone", Access::FullControl, RemotePolicy::Unrestricted).unwrap();
    set_device_access_with_policy(&auth, "phone", Access::ViewOnly, RemotePolicy::Unrestricted).unwrap();
    assert_eq!(
        ask(&auth, "phone", t0 + 5_000).map(|_| ()),
        Err(ManagementError { code: DEVICE_CHANGES_TOO_SOON_CODE, message: DEVICE_CHANGES_TOO_SOON_MESSAGE })
    );
    assert!(!auth.device("phone").unwrap().changes_requested());
    // The limit is per device.
    assert!(ask(&auth, "tablet", t0 + 5_000).unwrap().fresh);
    // After the cooldown it may ask again.
    assert!(ask(&auth, "phone", t0 + CHANGE_REQUEST_COOLDOWN_MS).unwrap().fresh);
}

#[test]
fn a_declined_request_waits_longer_before_asking_again() {
    let (_dir, auth) = auth_with(vec![connect_viewer("phone")]);
    let asked_at = now_ms().saturating_sub(2 * CHANGE_REQUEST_COOLDOWN_MS);
    ask(&auth, "phone", asked_at).unwrap();
    assert!(matches!(reject_device(&auth, "phone").unwrap(), RejectOutcome::ChangesDeclined(_)));
    let denied_at = now_ms();
    assert_eq!(
        ask(&auth, "phone", denied_at + CHANGE_REQUEST_COOLDOWN_MS).map(|_| ()),
        Err(ManagementError { code: DEVICE_CHANGES_DENIED_CODE, message: DEVICE_CHANGES_DENIED_MESSAGE })
    );
    assert!(!auth.device("phone").unwrap().changes_requested());
    assert!(ask(&auth, "phone", denied_at + CHANGE_DENIED_COOLDOWN_MS + 1_000).unwrap().fresh);
}

#[test]
fn a_view_only_host_refuses_the_request_without_opening_one() {
    let (dir, auth) = auth_with(vec![connect_viewer("phone")]);
    let on_disk = registry_file(&dir);
    assert_eq!(
        request_device_changes(&auth, "phone", RemotePolicy::Unrestricted, Access::ViewOnly, 1_700_000_000_000)
            .map(|_| ()),
        Err(ManagementError {
            code: DEVICE_CHANGES_HOST_VIEW_ONLY_CODE,
            message: DEVICE_CHANGES_HOST_VIEW_ONLY_MESSAGE,
        })
    );
    assert!(!auth.device("phone").unwrap().changes_requested());
    assert_eq!(registry_file(&dir), on_disk);
}

#[test]
fn a_change_request_notice_names_the_device_and_a_new_device_does_not() {
    use crate::web::push::events::Kind;
    let asking = Device {
        approval_code_hash: Some(crate::web::auth::devices::approval_code_hash("482913")),
        ..connect_viewer("phone")
    };
    let notice = crate::web::auth::pairing::device_notice(&asking, "host".into(), "/state".into(), 7);
    assert_eq!(notice.kind, Kind::DeviceChangesRequested);
    assert_eq!(notice.chat_title.as_deref(), Some("Phone phone"));
    assert_eq!(notice.id, "device-changes:phone:7");
    assert_eq!(notice.excluded_device.as_deref(), Some("phone"));

    let paired = Device { approval: Approval::Pending, ..asking };
    let notice = crate::web::auth::pairing::device_notice(&paired, "host".into(), "/state".into(), 7);
    assert_eq!(notice.kind, Kind::DevicePaired);
    assert_eq!(notice.chat_title, None);
    assert_eq!(notice.id, "device-paired:phone");
}

#[test]
fn only_a_view_only_connect_device_without_a_request_is_offered_make_changes() {
    let viewer = connect_viewer("phone");
    assert!(viewer.can_request_changes());
    let asking = Device {
        approval_code_hash: Some(crate::web::auth::devices::approval_code_hash("482913")),
        ..connect_viewer("asking")
    };
    assert!(!asking.can_request_changes());
    assert!(!Device { access: Access::FullControl, ..connect_viewer("full") }.can_request_changes());
    assert!(!Device { origin: DeviceOrigin::Paired, ..connect_viewer("paired") }.can_request_changes());
    assert!(!Device { revoked: true, ..connect_viewer("revoked") }.can_request_changes());
    assert!(!Device { approval: Approval::Pending, ..connect_viewer("pending") }.can_request_changes());
}
