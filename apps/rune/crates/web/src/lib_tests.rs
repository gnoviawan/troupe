use super::{hash_without_host_local, host_local_token};

#[test]
fn the_fragment_token_is_read_and_removed_from_the_route() {
    assert_eq!(host_local_token("#hostLocalToken=abc"), Some("abc".into()));
    assert_eq!(host_local_token("#/c/chat-1&hostLocalToken=abc"), Some("abc".into()));
    assert_eq!(host_local_token("#hostLocalToken="), None);
    assert_eq!(host_local_token("#/"), None);
    assert_eq!(hash_without_host_local("#hostLocalToken=abc"), "");
    assert_eq!(hash_without_host_local("#/c/chat-1&hostLocalToken=abc"), "#/c/chat-1");
}
