use super::*;

#[test]
fn a_bridge_tag_verifies_and_names_its_channel() {
    let value = header_value("chan_A-1").expect("tag");
    assert_eq!(verify(&value), Some("chan_A-1"));
    assert_eq!(rate_peer(&value).as_deref(), Some("relay:chan_A-1"));
}

#[test]
fn a_forged_or_malformed_tag_is_refused() {
    // A tunnel client cannot guess the per-process secret.
    assert_eq!(verify("forged.chan"), None);
    assert_eq!(verify("chan"), None);
    let value = header_value("chan").unwrap();
    let (secret, _) = value.split_once('.').unwrap();
    assert_eq!(verify(&format!("{secret}.")), None);
    assert_eq!(verify(&format!("{secret}.bad id")), None);
    assert_eq!(verify(&format!("{secret}.{}", "a".repeat(65))), None);
    assert_eq!(header_value("bad.id"), None);
}
