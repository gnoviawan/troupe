//! Property test for how a forwarded request's peer reaches the write predicate (#3012,
//! P1.3ad), from d1c3594bc (#2506): a cloudflared tunnel or reverse proxy forwards public
//! browsers to the host from a loopback socket, and `is_loopback()` alone counted them as the
//! local user. `effective_peer` now reads a loopback peer that carries any proxy header as
//! unspecified, so write and enrollment decisions treat it as remote.
//!
//! Peers are generated as IPv4 or IPv6, loopback or not, on any port; headers as any subset of
//! the forwarding headers listed below in random letter case, mixed with unrelated headers. The
//! oracle is the documented rule: a peer is local only when it is loopback and names no proxy;
//! then the write predicate's order applies (shared-live deny, administrator policy unless a
//! local peer proved the host-local credential, then local or the remote opt-in). In tests the
//! live remote-writes choice is per thread and unset, so the opt-in is the startup flag.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

use axum::http::{HeaderMap, HeaderName, HeaderValue};
use proptest::prelude::*;

use super::{effective_peer, write_decision_with_policy, WriteDecision, WriteFlags};
use crate::web::host_policy::RemotePolicy;

/// The forwarding headers the host must recognize, written out here rather than read from
/// `PROXY_HEADERS`, so a header dropped from that list fails the property.
const FORWARDING_HEADERS: [&str; 11] = [
    "forwarded",
    "via",
    "x-forwarded-for",
    "x-forwarded-host",
    "x-forwarded-proto",
    "x-real-ip",
    "x-client-ip",
    "true-client-ip",
    "cf-connecting-ip",
    "cf-ray",
    "tailscale-user-login",
];

fn ip() -> impl Strategy<Value = IpAddr> {
    prop_oneof![
        3 => Just(IpAddr::V4(Ipv4Addr::LOCALHOST)),
        1 => (0u8..=255).prop_map(|last| IpAddr::V4(Ipv4Addr::new(127, 0, 0, last))),
        2 => Just(IpAddr::V6(Ipv6Addr::LOCALHOST)),
        2 => any::<[u8; 4]>().prop_map(|o| IpAddr::V4(Ipv4Addr::from(o))),
        1 => any::<[u16; 8]>().prop_map(|s| IpAddr::V6(Ipv6Addr::from(s))),
    ]
}

/// `name` with each ASCII letter in a random case.
fn any_case(name: &'static str) -> impl Strategy<Value = String> {
    proptest::collection::vec(any::<bool>(), name.len()).prop_map(move |upper| {
        name.chars()
            .zip(upper)
            .map(|(c, up)| if up { c.to_ascii_uppercase() } else { c })
            .collect()
    })
}

fn headers() -> impl Strategy<Value = (HeaderMap, bool)> {
    let proxy = proptest::sample::select(&FORWARDING_HEADERS[..]).prop_flat_map(any_case);
    let other = proptest::sample::select(
        &[
            "accept",
            "user-agent",
            "x-forwarded",
            "forwarded-for",
            "cf-visitor-id",
            "x-real-ip-hint",
            "origin",
        ][..],
    )
    .prop_flat_map(any_case);
    (
        proptest::collection::vec(proxy, 0..3),
        proptest::collection::vec(other, 0..3),
    )
        .prop_map(|(proxies, others)| {
            let mut headers = HeaderMap::new();
            for name in proxies.iter().chain(&others) {
                let name = HeaderName::from_bytes(name.as_bytes()).expect("a header name");
                headers.append(name, HeaderValue::from_static("203.0.113.9"));
            }
            (headers, !proxies.is_empty())
        })
}

fn policy() -> impl Strategy<Value = RemotePolicy> {
    prop_oneof![
        Just(RemotePolicy::Unrestricted),
        Just(RemotePolicy::ViewOnly),
        Just(RemotePolicy::Off),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    #[test]
    fn a_forwarded_loopback_peer_is_decided_as_remote(
        ip in ip(),
        port in any::<u16>(),
        (headers, proxied) in headers(),
        allow_remote_writes in any::<bool>(),
        shared_live_writes_denied in any::<bool>(),
        policy in policy(),
        host_local_proof in any::<bool>(),
    ) {
        let peer = SocketAddr::new(ip, port);
        let effective = effective_peer(peer, &headers);

        let local = ip.is_loopback() && !proxied;
        prop_assert_eq!(effective.port(), port);
        if ip.is_loopback() && proxied {
            prop_assert!(effective.ip().is_unspecified(), "{} -> {}", peer, effective);
        } else {
            prop_assert_eq!(effective, peer);
        }

        let flags = WriteFlags { allow_remote_writes, shared_live_writes_denied };
        let want = if shared_live_writes_denied {
            WriteDecision::DeniedSharedLive
        } else if matches!(policy, RemotePolicy::ViewOnly | RemotePolicy::Off) && !(host_local_proof && local) {
            WriteDecision::DeniedAdminPolicy
        } else if local {
            WriteDecision::Allowed
        } else if allow_remote_writes {
            WriteDecision::AdmittedByOptIn
        } else {
            WriteDecision::DeniedRemotePeer
        };
        prop_assert_eq!(
            write_decision_with_policy(effective, flags, policy, host_local_proof),
            want,
            "peer {} proxied {}", peer, proxied
        );
    }
}
