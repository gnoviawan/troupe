use crate::machine::{Config, HostLocalCredential, take_host_local_token};

#[test]
fn the_fragment_token_is_removed_from_the_hash_and_from_debug() {
    let secret = "host-local-secret";
    let taken = take_host_local_token(&format!("#/c/chat&hostLocalToken={secret}"));
    assert_eq!(taken.token.as_deref(), Some(secret));
    assert_eq!(taken.hash, "#/c/chat");
    assert!(!format!("{taken:?}").contains(secret));
    assert!(!taken.hash.contains(secret));

    let only = take_host_local_token("#hostLocalToken=ab%63");
    assert_eq!(only.token.as_deref(), Some("abc"));
    assert_eq!(only.hash, "");

    let empty = take_host_local_token("#hostLocalToken=");
    assert_eq!(empty.token, None);
    assert_eq!(empty.hash, "");

    let route = take_host_local_token("#/snapshots");
    assert_eq!(route.token, None);
    assert_eq!(route.hash, "#/snapshots");

    let config = Config {
        base_url: "http://127.0.0.1:8080".into(),
        token: None,
        device_id: "device".into(),
        client_instance_id: "tab".into(),
        seed: 1,
        expected_host_id: None,
        host_local: Some(HostLocalCredential::new(|| Some(secret.to_owned()))),
        device: None,
    };
    assert!(!format!("{config:?}").contains(secret));
}
