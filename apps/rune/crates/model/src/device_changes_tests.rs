use troupe_protocol::ws::DeviceAccess;

use super::*;

fn auth(access: DeviceAccess, changes_requested: bool, code: Option<&str>) -> ChangesAuth {
    ChangesAuth {
        key: Some("host-1:dev-1".into()),
        access: Some(access),
        changes_requested,
        can_request_changes: !changes_requested && access == DeviceAccess::ViewOnly,
        code: code.map(str::to_owned),
        host_name: Some("HOME".into()),
    }
}

#[test]
fn copy_matches_react() {
    assert_eq!(changes_request_title("Pixel 8"), "Pixel 8 wants to make changes");
    assert_eq!(changes_request_check("Pixel 8", "482913"), "Check that Pixel 8 shows 482 913.");
    assert_eq!(changes_code_label("Pixel 8"), "Code shown on Pixel 8");
    assert_eq!(changes_approved_toast("HOME"), "You can make changes on HOME now.");
    assert_eq!(copy::MAKE_CHANGES, "Make changes");
    assert_eq!(format_approval_code("482913"), "482 913");
    assert_eq!(format_approval_code("12"), "12");
    let home = Some("HOME");
    assert_eq!(changes_status_line(&ChangesStatus::Available, home), "View only on HOME");
    assert_eq!(changes_status_line(&ChangesStatus::Asking, home), "Asking HOME…");
    assert_eq!(
        changes_status_line(&ChangesStatus::Refused(ChangesRefusal::Denied), home),
        "HOME said no for now. Try again in a few minutes."
    );
    assert_eq!(
        changes_status_line(&ChangesStatus::Refused(ChangesRefusal::TooSoon), home),
        "Wait a minute, then try again."
    );
    assert_eq!(
        changes_status_line(&ChangesStatus::Refused(ChangesRefusal::HostViewOnly), home),
        "HOME lets devices view only. Change it on HOME in Settings > Remote access."
    );
    assert_eq!(
        changes_status_line(&ChangesStatus::Refused(ChangesRefusal::AdminViewOnly), home),
        "Limited to view-only by your administrator"
    );
    assert_eq!(
        changes_status_line(&ChangesStatus::Refused(ChangesRefusal::Busy), home),
        "Too many devices are waiting for HOME. Try again later."
    );
    assert_eq!(changes_status_line(&ChangesStatus::Refused(ChangesRefusal::Failed), home), "Couldn't ask. Try again.");
    assert_eq!(changes_status_line(&ChangesStatus::Available, None), "View only on this computer");
}

#[test]
fn refusal_codes_map_like_react() {
    assert_eq!(ChangesRefusal::from_code("DEVICE_CHANGES_DENIED"), ChangesRefusal::Denied);
    assert_eq!(ChangesRefusal::from_code("DEVICE_CHANGES_TOO_SOON"), ChangesRefusal::TooSoon);
    assert_eq!(ChangesRefusal::from_code("DEVICE_CHANGES_HOST_VIEW_ONLY"), ChangesRefusal::HostViewOnly);
    assert_eq!(ChangesRefusal::from_code("REMOTE_POLICY_VIEW_ONLY"), ChangesRefusal::AdminViewOnly);
    assert_eq!(ChangesRefusal::from_code("PAIRING_PENDING_LIMIT"), ChangesRefusal::Busy);
    assert_eq!(ChangesRefusal::from_code("timeout"), ChangesRefusal::Failed);
    assert!(!ChangesRefusal::HostViewOnly.can_ask_again());
    assert!(!ChangesRefusal::AdminViewOnly.can_ask_again());
    assert!(ChangesRefusal::Denied.can_ask_again());
}

#[test]
fn a_device_that_cannot_ask_stays_idle() {
    let mut s = ThisDeviceChanges::default();
    let paired = ChangesAuth { can_request_changes: false, ..auth(DeviceAccess::ViewOnly, false, None) };
    assert_eq!(s.note_authenticated(paired), ChangesOutcome::Nothing);
    assert_eq!(s.status, ChangesStatus::None);
    assert_eq!(s.note_authenticated(auth(DeviceAccess::FullControl, false, None)), ChangesOutcome::Nothing);
    assert_eq!(s.status, ChangesStatus::None);
}

#[test]
fn the_enrollment_code_shows_without_asking_again() {
    let mut s = ThisDeviceChanges::default();
    let out = s.note_authenticated(auth(DeviceAccess::ViewOnly, true, Some("482913")));
    assert_eq!(out, ChangesOutcome::Nothing);
    assert_eq!(s.code(), Some("482913"));
}

#[test]
fn a_sign_in_without_a_code_fetches_one_only_when_this_device_holds_none() {
    let mut s = ThisDeviceChanges::default();
    assert_eq!(s.note_authenticated(auth(DeviceAccess::ViewOnly, true, None)), ChangesOutcome::FetchCode);
    assert_eq!(s.status, ChangesStatus::Asking);
    s.apply_code("105377".into());
    assert_eq!(s.code(), Some("105377"));

    // Every reconnect replies `changesRequested` without a code: keep showing
    // it while checking it with the host.
    assert_eq!(s.note_authenticated(auth(DeviceAccess::ViewOnly, true, None)), ChangesOutcome::RefreshCode);
    assert_eq!(s.code(), Some("105377"));
    s.apply_code("105377".into());
    assert_eq!(s.note_authenticated(auth(DeviceAccess::ViewOnly, true, None)), ChangesOutcome::RefreshCode);
    // A code renewed meanwhile (another window, or expiry) replaces it.
    s.apply_code("730118".into());
    assert_eq!(s.code(), Some("730118"));
    // A failed re-check keeps the code.
    assert_eq!(s.note_authenticated(auth(DeviceAccess::ViewOnly, true, None)), ChangesOutcome::RefreshCode);
    s.apply_refusal("PAIRING_PENDING_LIMIT");
    assert_eq!(s.code(), Some("730118"));
    // A late reply after the re-check settled changes nothing.
    s.apply_code("999999".into());
    assert_eq!(s.code(), Some("730118"));

    // Another host does not reuse it.
    let other = ChangesAuth { key: Some("host-2:dev-1".into()), ..auth(DeviceAccess::ViewOnly, true, None) };
    assert_eq!(s.note_authenticated(other), ChangesOutcome::FetchCode);
}

#[test]
fn make_changes_asks_and_shows_the_code_or_the_refusal() {
    let mut s = ThisDeviceChanges::default();
    assert_eq!(s.note_authenticated(auth(DeviceAccess::ViewOnly, false, None)), ChangesOutcome::Nothing);
    assert_eq!(s.status, ChangesStatus::Available);
    assert!(s.offers_ask());
    assert!(s.begin_ask());
    assert_eq!(s.status, ChangesStatus::Asking);
    assert!(!s.begin_ask(), "one request at a time");
    s.apply_code("482913".into());
    assert_eq!(s.code(), Some("482913"));

    let mut s = ThisDeviceChanges::default();
    s.note_authenticated(auth(DeviceAccess::ViewOnly, false, None));
    assert!(s.begin_ask());
    s.apply_refusal("DEVICE_CHANGES_HOST_VIEW_ONLY");
    assert_eq!(s.status, ChangesStatus::Refused(ChangesRefusal::HostViewOnly));
    assert!(!s.offers_ask());
    assert!(!s.begin_ask());
}

#[test]
fn a_denial_stays_across_reconnects() {
    let mut s = ThisDeviceChanges::default();
    s.note_authenticated(auth(DeviceAccess::ViewOnly, false, None));
    s.begin_ask();
    s.apply_refusal("DEVICE_CHANGES_DENIED");
    s.note_authenticated(auth(DeviceAccess::ViewOnly, false, None));
    assert_eq!(s.status, ChangesStatus::Refused(ChangesRefusal::Denied));
    assert!(s.offers_ask());
}

#[test]
fn approval_is_reported_once_with_the_host_name() {
    let mut s = ThisDeviceChanges::default();
    s.note_authenticated(auth(DeviceAccess::ViewOnly, true, Some("482913")));
    assert_eq!(
        s.note_authenticated(ChangesAuth { host_name: None, ..auth(DeviceAccess::FullControl, false, None) }),
        ChangesOutcome::Approved("HOME".into())
    );
    assert_eq!(s.status, ChangesStatus::None);
    assert_eq!(s.note_authenticated(auth(DeviceAccess::FullControl, false, None)), ChangesOutcome::Nothing);
}

#[test]
fn switching_to_a_host_with_full_control_is_not_an_approval() {
    let mut s = ThisDeviceChanges::default();
    s.note_authenticated(auth(DeviceAccess::ViewOnly, true, Some("482913")));
    let other = ChangesAuth {
        key: Some("host-2:dev-1".into()),
        host_name: Some("WORK".into()),
        ..auth(DeviceAccess::FullControl, false, None)
    };
    assert_eq!(s.note_authenticated(other), ChangesOutcome::Nothing);
}

#[test]
fn a_closed_request_offers_make_changes_again() {
    let mut s = ThisDeviceChanges::default();
    s.note_authenticated(auth(DeviceAccess::ViewOnly, true, Some("482913")));
    assert_eq!(s.note_authenticated(auth(DeviceAccess::ViewOnly, false, None)), ChangesOutcome::Closed);
    assert_eq!(s.status, ChangesStatus::Available);
    // A code arriving after the request closed is ignored.
    s.apply_code("105377".into());
    assert_eq!(s.code(), None);
}
