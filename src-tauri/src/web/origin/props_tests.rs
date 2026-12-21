//! Properties for the request-origin check (#3012, P1.3m), from 6098b6433 (#861): a browser
//! page on another origin must not drive this server's WebSocket or state-changing routes.
//!
//! Origins are generated as parts (scheme, host, port) and written with or without the parts
//! that make an origin invalid (a path, a query, a fragment, user info, a space). The oracle is
//! the documented rule, worked on the parts: a checked request is allowed when its origin is in
//! the allow-list, or names the request's own `Host` (host compared in lower case without a
//! trailing dot, ports compared after the scheme's default fills a missing one).
//!
//! A linked Connect app origin is also accepted, regardless of the allow-list and `Host`; no
//! origin generated here is ever linked, so that path is left to `tests.rs`.

use proptest::prelude::*;
use proptest::sample::select;

use super::{origin_allowed, OriginPolicy};

const HOSTS: [&str; 8] = [
    "troupe.example.com",
    "TROUPE.example.com",
    "troupe.example.com.",
    "evil.example",
    "troupe.example.com.evil.example",
    "127.0.0.1",
    "[::1]",
    "localhost",
];
const PORTS: [Option<u16>; 4] = [None, Some(80), Some(443), Some(8080)];

/// An origin as parts, and how it is written.
#[derive(Clone, Debug)]
struct Origin {
    scheme: &'static str,
    host: &'static str,
    port: Option<u16>,
    /// Text that makes the origin invalid, placed where it belongs, or `""`.
    junk: &'static str,
}

impl Origin {
    fn valid(&self) -> bool {
        self.junk.is_empty()
            && matches!(self.scheme.to_ascii_lowercase().as_str(), "http" | "https")
    }

    fn scheme(&self) -> String {
        self.scheme.to_ascii_lowercase()
    }

    /// The host as compared: lower case, no brackets, no trailing dot.
    fn host(&self) -> String {
        self.host
            .trim_start_matches('[')
            .trim_end_matches(']')
            .trim_end_matches('.')
            .to_ascii_lowercase()
    }

    fn port(&self) -> u16 {
        self.port
            .unwrap_or(if self.scheme() == "https" { 443 } else { 80 })
    }

    fn same(&self, other: &Origin) -> bool {
        self.scheme() == other.scheme()
            && self.host() == other.host()
            && self.port() == other.port()
    }

    fn written(&self) -> String {
        let port = self.port.map(|p| format!(":{p}")).unwrap_or_default();
        match self.junk {
            "me@" => format!("{}://me@{}{port}", self.scheme, self.host),
            junk => format!("{}://{}{port}{junk}", self.scheme, self.host),
        }
    }
}

fn origin(junk: bool) -> impl Strategy<Value = Origin> {
    let junks: &'static [&'static str] = if junk {
        &["", "/", "/path", "?q=1", "#f", "me@", " x"]
    } else {
        &[""]
    };
    (
        select(&["https", "http", "HTTPS", "ftp"][..]),
        select(&HOSTS[..]),
        select(&PORTS[..]),
        select(junks),
    )
        .prop_map(|(scheme, host, port, junk)| Origin {
            scheme,
            host,
            port,
            junk,
        })
}

/// A `Host` header: a host and an optional port.
fn host_header() -> impl Strategy<Value = (&'static str, Option<u16>)> {
    (select(&HOSTS[..]), select(&PORTS[..]))
}

fn written_host((host, port): (&str, Option<u16>)) -> String {
    format!(
        "{host}{}",
        port.map(|p| format!(":{p}")).unwrap_or_default()
    )
}

/// Whether the request's `Host` names `origin`: same host, and the header's port (or the
/// origin scheme's default when the header has none) equals the origin's port.
fn names_host(origin: &Origin, (host, port): (&'static str, Option<u16>)) -> bool {
    let header = Origin {
        scheme: origin.scheme,
        host,
        port: None,
        junk: "",
    };
    let default = if origin.scheme() == "https" { 443 } else { 80 };
    header.host() == origin.host() && port.unwrap_or(default) == origin.port()
}

proptest! {
    /// A WebSocket upgrade or a state-changing request is allowed exactly when its origin is a
    /// valid http(s) origin that is listed, or that names the request's own host and port.
    #[test]
    fn a_checked_request_is_allowed_only_from_its_own_or_a_listed_origin(
        origin in origin(true),
        host in host_header(),
        listed in proptest::collection::vec(origin(false).prop_filter("an http(s) origin", Origin::valid), 0..3),
        (method, path) in select(&[("GET", "/ws"), ("GET", "/terminal/ws"), ("POST", "/api/x"), ("PUT", "/api/x"), ("PATCH", "/a"), ("DELETE", "/a")][..]),
    ) {
        let list: Vec<String> = listed.iter().map(Origin::written).collect();
        let policy = if list.is_empty() { OriginPolicy::default() } else { OriginPolicy::parse_list(&list.join(", ")).expect("valid origins") };
        let expected = origin.valid() && (listed.iter().any(|l| l.same(&origin)) || names_host(&origin, host));
        let written = origin.written();
        prop_assert_eq!(
            origin_allowed(method, path, Some(&written), Some(&written_host(host)), &policy),
            expected,
            "{} {} from {:?} to host {:?}, listed {:?}", method, path, written, written_host(host), list
        );
    }

    /// Reads off the WebSocket paths, and requests with no `Origin`, are never refused.
    #[test]
    fn reads_and_requests_without_an_origin_pass(
        origin in origin(true),
        host in host_header(),
        method in select(&["GET", "HEAD", "OPTIONS"][..]),
        path in select(&["/api/x", "/", "/ws/x", "/terminal"][..]),
        blank in select(&[None, Some(""), Some("   ")][..]),
        state_changing in select(&[("POST", "/api/x"), ("GET", "/ws")][..]),
    ) {
        let policy = OriginPolicy::default();
        prop_assert!(origin_allowed(method, path, Some(&origin.written()), Some(&written_host(host)), &policy));
        prop_assert!(origin_allowed(state_changing.0, state_changing.1, blank, Some(&written_host(host)), &policy));
    }

    /// An allow-list entry matches the same origin in any accepted spelling (letter case, an
    /// explicit default port, a trailing dot), and no other.
    #[test]
    fn a_listed_origin_matches_every_spelling_of_itself(listed in origin(false), other in origin(false)) {
        prop_assume!(listed.valid() && other.valid());
        let policy = OriginPolicy::parse_list(&listed.written()).expect("a valid origin");
        prop_assert_eq!(policy.contains(&other.written()), listed.same(&other), "{:?} listed, {:?} asked", listed.written(), other.written());
    }

    /// A `Host` header without a port means the scheme's default port: an origin on another
    /// port of the same host is not its own. The property above rarely builds this case.
    #[test]
    fn a_host_without_a_port_is_the_default_port(
        host in select(&HOSTS[..]),
        scheme in select(&["http", "https"][..]),
        port in select(&[None, Some(80), Some(443), Some(8080)][..]),
    ) {
        let origin = Origin { scheme, host, port, junk: "" };
        let default = if scheme == "https" { 443 } else { 80 };
        let expected = origin.port() == default;
        prop_assert_eq!(
            origin_allowed("POST", "/api/x", Some(&origin.written()), Some(host), &OriginPolicy::default()),
            expected,
            "{:?} to host {:?}", origin.written(), host
        );
    }
}
