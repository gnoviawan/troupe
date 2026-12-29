use super::*;
use serde_json::json;

#[test]
fn meta_joins_the_parts_the_host_sent() {
    assert_eq!(
        meta(Some("12 Dec"), Some(14), Some("09:30"), Some("Dina's iPhone")),
        "Since 12 Dec · used 14 times · last 09:30 · allowed on Dina's iPhone"
    );
    assert_eq!(meta(Some("15 Dec"), Some(22), None, None), "Since 15 Dec · used 22 times");
    assert_eq!(meta(Some("15 Dec"), Some(1), None, None), "Since 15 Dec · used 1 time");
    assert_eq!(meta(Some("15 Dec"), Some(0), None, None), "Since 15 Dec · not used yet");
    let covers = || Some("Covers every command".to_owned());
    assert_eq!(line(covers(), meta(Some("15 Dec"), Some(0), None, None)), "Covers every command · since 15 Dec · not used yet");
    assert_eq!(line(covers(), meta(None, Some(1), None, None)), "Covers every command · used 1 time");
    assert_eq!(line(covers(), String::new()), "Covers every command");
    assert_eq!(line(None, meta(Some("15 Dec"), None, None, None)), "Since 15 Dec");
    assert_eq!(meta(None, None, None, Some("this computer")), "allowed on this computer");
    assert_eq!(meta(None, None, None, None), "");
}

#[test]
fn rules_skip_an_entry_they_cannot_read_and_keep_the_rest() {
    let view = json!({"rules": [
        {"id":"r1","memberId":"leo","label":"Leo replies","match":{"toolName":"send"},"createdAt":5,
         "createdByDevice":null,"uses":2,"lastUsedAt":null,"enabled":true,"later":1},
        {"id":"broken"}
    ]});
    let read = rules(&view).expect("a list");
    assert_eq!(read.len(), 1);
    assert_eq!((read[0].uses, read[0].enabled), (Some(2), true));
    assert!(rules(&json!({"members": []})).is_none(), "an older view has no list");
    let one = rule(&json!({"rule": {"id":"r2","memberId":"mia","label":"Mia replies","enabled":true}}));
    assert_eq!(one.map(|r| r.id).as_deref(), Some("r2"));
}

#[test]
fn every_host_category_has_its_icon_and_a_new_one_gets_the_lock() {
    let list = always_asks(&json!([{"id":"payments","label":"Paying"},{"id":"new","label":"New"}])).unwrap();
    assert_eq!(always_icon(&list[0].id), "Banknote");
    assert_eq!(always_icon(&list[1].id), "Lock");
    assert_eq!(always_icon(CHECK_FIRST), "AlertTriangle");
}

#[test]
fn unknown_commands_are_recognised_in_code_and_words() {
    assert!(unknown_command("not_implemented", ""));
    assert!(unknown_command("bad_request", "Unknown command crew_rules"));
    assert!(!unknown_command("VALIDATION_ERROR", "missing field `deviceId`"));
}

#[test]
fn only_devices_marked_true_may_approve() {
    let ids = approvers(&json!([
        {"id":"a","canApprove":true}, {"id":"b","canApprove":false}, {"id":"c"}
    ]));
    assert_eq!(ids.into_iter().collect::<Vec<_>>(), ["a"]);
}

#[test]
fn a_device_row_offers_the_choice_only_when_it_would_do_something() {
    let ok = DeviceFacts { support: Support::Yes, manages: true, compat: false, own: false, full_control: true };
    assert_eq!(device_control(ok), DeviceControl::Choice);
    assert_eq!(device_control(DeviceFacts { own: true, ..ok }), DeviceControl::OwnDevice);
    assert_eq!(device_control(DeviceFacts { full_control: false, ..ok }), DeviceControl::NeedsFullControl);
    for hidden in [
        DeviceFacts { support: Support::No, ..ok },
        DeviceFacts { support: Support::Unknown, ..ok },
        DeviceFacts { manages: false, ..ok },
        DeviceFacts { compat: true, ..ok },
    ] {
        assert_eq!(device_control(hidden), DeviceControl::Label);
    }
}
