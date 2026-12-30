use super::*;
use crate::settings_troupe_connect_tests::{on_relay_of, sample_session};
use crate::tests::loaded;

const RELAY: &str = "https://connect.usetroupe.dev/v1/relay/host-remote-3";

#[test]
fn a_relay_on_the_sessions_issuer_gets_the_connect_header() {
    let session = sample_session();
    assert_eq!(
        connect_bearer_for_relay(RELAY, Some(&session)),
        Some((RELAY_CONNECT_AUTH_HEADER.to_owned(), "Bearer tok_1".to_owned()))
    );
}

#[test]
fn a_relay_on_another_issuer_or_an_insecure_issuer_gets_nothing() {
    let session = sample_session();
    assert_eq!(
        connect_bearer_for_relay("https://other.example.com/v1/relay/host-remote-3", Some(&session)),
        None
    );
    let mut plain = sample_session();
    plain.connect_url = "http://connect.usetroupe.dev".into();
    assert_eq!(connect_bearer_for_relay("http://connect.usetroupe.dev/v1/relay/h", Some(&plain)), None);
    let mut loopback = sample_session();
    loopback.connect_url = "http://127.0.0.1:8787".into();
    assert!(connect_bearer_for_relay("http://127.0.0.1:8787/v1/relay/h", Some(&loopback)).is_some());
    assert_eq!(connect_bearer_for_relay(RELAY, None), None);
}

#[test]
fn the_live_relay_route_carries_the_header_and_other_routes_do_not() {
    let mut s = loaded();
    on_relay_of(&mut s, false);
    s.connect(crate::host::Host::quiet());
    assert_eq!(
        s.session.host.as_ref().expect("host").relay_auth(),
        Some(&(RELAY_CONNECT_AUTH_HEADER.to_owned(), "Bearer tok_1".to_owned())),
        "relay HTTP and its /health probe authenticate to the edge"
    );

    // Signing out removes it from the live route.
    s.troupe_connect_clear_session_state();
    assert_eq!(s.session.host.as_ref().expect("host").relay_auth(), None);

    // A session from another issuer never reaches the relay.
    let mut s = loaded();
    on_relay_of(&mut s, false);
    let mut other = sample_session();
    other.connect_url = "https://self.example.com".into();
    s.troupe_connect.model.session = Some(other);
    s.connect(crate::host::Host::quiet());
    assert_eq!(s.session.host.as_ref().expect("host").relay_auth(), None);

    // A direct route of the same host is not a relay: no header.
    let mut s = loaded();
    on_relay_of(&mut s, false);
    s.session.server = "https://box.tailnet.example:4000".into();
    s.connect(crate::host::Host::quiet());
    assert_eq!(s.session.host.as_ref().expect("host").relay_auth(), None);
}

#[test]
fn the_pages_relay_sockets_offer_the_signed_in_session() {
    let mut s = loaded();
    s.troupe_connect.model.session = Some(sample_session());
    let bearer = s.relay_socket_bearer().expect("signed in");
    assert_eq!(
        client::relay_bearer::subprotocols(&format!("{}/ws", RELAY.replacen("https://", "wss://", 1)), Some(&bearer)),
        Some(["troupe-relay.v1".to_owned(), "troupe-connect-bearer.tok_1".to_owned()]),
        "a relay socket on the issuer is admitted as the account's"
    );
    assert_eq!(
        client::relay_bearer::subprotocols("wss://other.example.com/v1/relay/host-remote-3/ws", Some(&bearer)),
        None
    );

    s.troupe_connect.model.session.as_mut().expect("session").session_token.clear();
    assert!(s.relay_socket_bearer().is_none(), "an emptied session offers nothing");
    s.troupe_connect.model.session = None;
    assert!(s.relay_socket_bearer().is_none(), "signed out offers nothing");
}
