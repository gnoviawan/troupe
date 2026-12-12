use troupe_protocol::ws::DeviceAccess;

use super::*;

#[test]
fn copy_matches_react() {
    assert_eq!(changes_request_title("Pixel 8"), "Pixel 8 wants to make changes");
    assert_eq!(changes_request_check("Pixel 8", "482913"), "Check that Pixel 8 shows 482 913.");
    assert_eq!(changes_code_label("Pixel 8"), "Code shown on Pixel 8");
    assert_eq!(changes_approved_toast("HOME"), "You can make changes on HOME now.");
    assert_eq!(copy::VIEW_ONLY_FOR_NOW, "View only for now · show this code to make changes");
    assert_eq!(format_approval_code("482913"), "482 913");
    assert_eq!(format_approval_code("12"), "12");
}

#[test]
fn a_device_that_is_not_asking_stays_idle() {
    let mut s = ThisDeviceChanges::default();
    assert_eq!(s.note_authenticated(Some(DeviceAccess::ViewOnly), false, None, None), ChangesOutcome::Nothing);
    assert_eq!(s.note_authenticated(Some(DeviceAccess::FullControl), false, None, None), ChangesOutcome::Nothing);
    assert_eq!(s, ThisDeviceChanges::None);
}

#[test]
fn the_enrollment_code_shows_without_asking_again() {
    let mut s = ThisDeviceChanges::default();
    let out = s.note_authenticated(Some(DeviceAccess::ViewOnly), true, Some("482913".into()), Some("HOME".into()));
    assert_eq!(out, ChangesOutcome::Nothing);
    assert_eq!(s.code(), Some("482913"));
}

#[test]
fn a_later_sign_in_without_a_code_fetches_a_fresh_one() {
    let mut s = ThisDeviceChanges::default();
    assert_eq!(
        s.note_authenticated(Some(DeviceAccess::ViewOnly), true, None, Some("HOME".into())),
        ChangesOutcome::FetchCode
    );
    assert_eq!(s.code(), None);
    s.apply_code("105377".into());
    assert_eq!(s.code(), Some("105377"));
}

#[test]
fn approval_is_reported_once_with_the_host_name() {
    let mut s = ThisDeviceChanges::default();
    s.note_authenticated(Some(DeviceAccess::ViewOnly), true, Some("482913".into()), Some("HOME".into()));
    assert_eq!(
        s.note_authenticated(Some(DeviceAccess::FullControl), false, None, None),
        ChangesOutcome::Approved("HOME".into())
    );
    assert_eq!(s, ThisDeviceChanges::None);
    assert_eq!(s.note_authenticated(Some(DeviceAccess::FullControl), false, None, None), ChangesOutcome::Nothing);
}

#[test]
fn a_declined_request_closes_and_the_device_stays_view_only() {
    let mut s = ThisDeviceChanges::default();
    s.note_authenticated(Some(DeviceAccess::ViewOnly), true, Some("482913".into()), None);
    assert_eq!(s.note_authenticated(Some(DeviceAccess::ViewOnly), false, None, None), ChangesOutcome::Closed);
    assert_eq!(s, ThisDeviceChanges::None);
    // A code arriving after the request closed is ignored.
    s.apply_code("105377".into());
    assert_eq!(s.code(), None);
}
