use super::*;

#[test]
fn a_successful_authenticate_reply_to_the_same_id_authenticates_the_channel() {
    let mut watch = RelayAuthWatch::default();
    watch.observe_client(r#"{"id":"a1","type":"authenticate","payload":{"version":2}}"#);
    assert!(!watch.observe_host(r#"{"id":"other","ok":true}"#), "a reply to another request");
    assert!(!watch.authenticated());
    assert!(watch.observe_host(r#"{"id":"a1","ok":true,"payload":{}}"#));
    assert!(watch.authenticated());
}

#[test]
fn the_terminal_socket_reply_shape_also_counts() {
    let mut watch = RelayAuthWatch::default();
    watch.observe_client(r#"{"id":"t1","type":"authenticate","payload":{}}"#);
    assert!(watch.observe_host(r#"{"id":"t1","success":true}"#));
}

#[test]
fn refusals_pings_and_server_pushed_frames_do_not_authenticate() {
    let mut watch = RelayAuthWatch::default();
    // An unauthenticated client may ping forever; the host answers keepalives.
    watch.observe_client(r#"{"id":"p1","type":"ping","payload":{}}"#);
    assert!(!watch.observe_host(r#"{"id":"p1","ok":true,"payload":{}}"#));
    watch.observe_client(r#"{"id":"a1","type":"authenticate","payload":{}}"#);
    assert!(!watch.observe_host(
        r#"{"id":"a1","ok":false,"err":{"code":"PAIRING_INVALID","message":"x"}}"#
    ));
    // The refused id is spent; a forged later "ok" for it does not count.
    assert!(!watch.observe_host(r#"{"id":"a1","ok":true}"#));
    assert!(!watch.observe_host(r#"{"type":"event","event":"authChallenge","ok":true}"#));
    assert!(!watch.observe_host("not json"));
    assert!(!watch.authenticated());
}

#[test]
fn tracks_a_bounded_number_of_pending_authenticate_ids() {
    let mut watch = RelayAuthWatch::default();
    for n in 0..20 {
        watch.observe_client(&format!(r#"{{"id":"a{n}","type":"authenticate"}}"#));
    }
    assert!(!watch.observe_host(r#"{"id":"a19","ok":true}"#), "past the cap, ids are not tracked");
    assert!(watch.observe_host(r#"{"id":"a0","ok":true}"#));
}
