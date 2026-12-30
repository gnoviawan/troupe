use super::{RelayBearer, subprotocols};

fn bearer(token: &str, connect_url: &str) -> RelayBearer {
    RelayBearer { token: token.into(), connect_url: connect_url.into() }
}

const ISSUER: &str = "https://connect.example.com";

#[test]
fn a_relay_socket_on_the_issuer_origin_offers_the_session() {
    let b = bearer("tcs_abc.DEF-1~_", ISSUER);
    let got = subprotocols("wss://connect.example.com/v1/relay/host-b/ws", Some(&b));
    assert_eq!(
        got,
        Some(["troupe-relay.v1".to_owned(), "troupe-connect-bearer.tcs_abc.DEF-1~_".to_owned()])
    );
    let terminal = subprotocols("wss://Connect.Example.com:443/v1/relay/host-b/terminal/ws", Some(&b));
    assert!(terminal.is_some(), "case and the default port do not change the origin");
}

#[test]
fn no_session_offers_nothing() {
    assert_eq!(subprotocols("wss://connect.example.com/v1/relay/host-b/ws", None), None);
    let empty = bearer("", ISSUER);
    assert_eq!(subprotocols("wss://connect.example.com/v1/relay/host-b/ws", Some(&empty)), None);
}

#[test]
fn a_socket_off_the_issuer_origin_never_gets_the_token() {
    let b = bearer("tcs_abc", ISSUER);
    for url in [
        "wss://other-connect.example.com/v1/relay/host-b/ws",
        "wss://connect.example.com:8443/v1/relay/host-b/ws",
        "ws://connect.example.com/v1/relay/host-b/ws",
        "wss://user@connect.example.com/v1/relay/host-b/ws",
    ] {
        assert_eq!(subprotocols(url, Some(&b)), None, "{url}");
    }
}

#[test]
fn a_direct_socket_never_gets_the_token() {
    let b = bearer("tcs_abc", ISSUER);
    assert_eq!(subprotocols("wss://connect.example.com/ws", Some(&b)), None);
    assert_eq!(subprotocols("ws://192.168.1.20:4317/ws", Some(&b)), None);
    let local = bearer("tcs_abc", "http://localhost:8787");
    assert_eq!(subprotocols("ws://localhost:4317/ws", Some(&local)), None, "the same host, not a relay path");
}

#[test]
fn a_loopback_issuer_over_http_works_for_local_development() {
    let b = bearer("tcs_abc", "http://localhost:8787");
    assert!(subprotocols("ws://localhost:8787/v1/relay/host-b/ws", Some(&b)).is_some());
    let plain = bearer("tcs_abc", "http://connect.example.com");
    assert_eq!(subprotocols("ws://connect.example.com/v1/relay/host-b/ws", Some(&plain)), None);
}

#[test]
fn a_token_a_subprotocol_cannot_carry_is_not_sent() {
    for token in ["tcs abc", "tcs,abc", "tcs/abc", "tcs=abc"] {
        let b = bearer(token, ISSUER);
        assert_eq!(subprotocols("wss://connect.example.com/v1/relay/host-b/ws", Some(&b)), None, "{token}");
    }
}

#[test]
fn debug_hides_the_token() {
    let shown = format!("{:?}", bearer("tcs_secret", ISSUER));
    assert!(!shown.contains("tcs_secret"), "{shown}");
}
