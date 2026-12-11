use super::{account, valid_env_key, valid_project_id};

#[test]
fn account_matches_the_classic_desktop_key() {
    assert_eq!(
        account("11111111-2222-3333-4444-555555555555", "PATH"),
        Some("project:11111111-2222-3333-4444-555555555555:env:PATH".to_owned())
    );
}

#[test]
fn account_rejects_a_name_that_could_address_another_entry() {
    assert_eq!(account("proj:other", "TOKEN"), None);
    assert_eq!(account("../secrets", "TOKEN"), None);
    assert_eq!(account("p-1", "A=B"), None);
    assert_eq!(account("", "TOKEN"), None);
    assert_eq!(account("p-1", ""), None);
    assert!(valid_project_id("p-1"));
    assert!(valid_env_key("_TOKEN"));
    assert!(!valid_env_key("1TOKEN"));
}
