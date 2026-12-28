//! Property test for the link check that guards sign-in and elicitation links (#3012, P1.3ae),
//! from dd7ed0060 (#1539): an agent or MCP server could hand the host any link to open, so
//! `check_safe_url` admits only https, plus http to a loopback address on the host itself. A
//! remote device can never open a loopback link, and 62df29b62 (#1826) applies the same check
//! with `Opener::Remote` to an elicitation the host forwards to clients.
//!
//! Links are generated from a scheme (https, http, or one that is never allowed, in any letter
//! case), a host (loopback in each spelling, or a public or private name or address, including
//! look-alikes such as `localhost.example.com` and `[::ffff:127.0.0.1]`), and an optional port,
//! path and query; sometimes a space, tab, newline or control character is inserted anywhere.
//! The oracle is the documented rule, with loopback decided by this file's own host table.

use proptest::prelude::*;

use super::*;

/// A host spelling, and whether it names this machine's loopback interface.
const HOSTS: [(&str, bool); 14] = [
    ("localhost", true),
    ("LocalHost", true),
    ("127.0.0.1", true),
    ("127.1.2.3", true),
    ("127.255.255.254", true),
    ("[::1]", true),
    ("[0:0:0:0:0:0:0:1]", true),
    ("localhost.example.com", false),
    ("example.com", false),
    ("10.0.0.1", false),
    ("192.168.1.20", false),
    ("128.0.0.1", false),
    ("[::ffff:127.0.0.1]", false),
    ("[2001:db8::1]", false),
];

#[derive(Clone, Copy, Debug, PartialEq)]
enum Scheme {
    Https,
    Http,
    Never(&'static str),
}

fn scheme() -> impl Strategy<Value = (Scheme, String)> {
    let plain = prop_oneof![
        3 => Just(("https", Scheme::Https)),
        3 => Just(("http", Scheme::Http)),
        1 => Just(("ftp", Scheme::Never("ftp"))),
        1 => Just(("gopher", Scheme::Never("gopher"))),
        1 => Just(("ws", Scheme::Never("ws"))),
        1 => Just(("javascript", Scheme::Never("javascript"))),
    ];
    (plain, proptest::collection::vec(any::<bool>(), 10)).prop_map(|((name, scheme), upper)| {
        let written = name
            .chars()
            .zip(upper)
            .map(|(c, up)| if up { c.to_ascii_uppercase() } else { c })
            .collect();
        (scheme, written)
    })
}

fn link() -> impl Strategy<Value = (Scheme, bool, String)> {
    (
        scheme(),
        proptest::sample::select(&HOSTS[..]),
        proptest::option::of(1u16..),
        proptest::string::string_regex("(/[a-z0-9._~-]{0,6}){0,3}").expect("pattern"),
        proptest::option::of(
            proptest::string::string_regex("[a-z]{1,4}=[a-z0-9]{0,4}").expect("pattern"),
        ),
    )
        .prop_map(|((scheme, written), (host, loopback), port, path, query)| {
            let port = port.map(|p| format!(":{p}")).unwrap_or_default();
            let query = query.map(|q| format!("?{q}")).unwrap_or_default();
            (
                scheme,
                loopback,
                format!("{written}://{host}{port}{path}{query}"),
            )
        })
}

/// A character the check must refuse anywhere in a link.
fn unsafe_char() -> impl Strategy<Value = char> {
    prop_oneof![
        Just(' '),
        Just('\t'),
        Just('\n'),
        Just('\r'),
        Just('\u{0}'),
        Just('\u{7f}'),
        Just('\u{85}'),
        Just('\u{a0}'),
        Just('\u{2028}'),
    ]
}

fn opener() -> impl Strategy<Value = Opener> {
    prop_oneof![Just(Opener::Host), Just(Opener::Remote)]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    #[test]
    fn only_https_and_host_loopback_http_are_opened(
        (scheme, loopback, raw) in link(),
        opener in opener(),
        inserted in proptest::option::of((any::<prop::sample::Index>(), unsafe_char())),
    ) {
        let raw = match inserted {
            Some((at, c)) => {
                let nth = at.index(raw.chars().count() + 1);
                let cut = raw.char_indices().nth(nth).map_or(raw.len(), |(i, _)| i);
                format!("{}{c}{}", &raw[..cut], &raw[cut..])
            }
            None => raw,
        };
        let want = if inserted.is_some() {
            Err(UnsafeUrl::ControlOrWhitespace)
        } else {
            match (scheme, opener) {
                (Scheme::Https, _) => Ok(()),
                (Scheme::Http, _) if !loopback => Err(UnsafeUrl::HttpNotLoopback),
                (Scheme::Http, Opener::Host) => Ok(()),
                (Scheme::Http, Opener::Remote) => Err(UnsafeUrl::LoopbackForRemote),
                (Scheme::Never(_), _) => Err(UnsafeUrl::SchemeNotAllowed),
            }
        };
        let got = check_safe_url(&raw, opener);
        let verdict = got.as_ref().map(|_| ()).map_err(|e| *e);
        prop_assert_eq!(verdict, want, "{:?} via {:?}", raw, opener);
        if let Ok(url) = got {
            prop_assert_eq!(Some(url), url::Url::parse(&raw).ok(), "the link as parsed");
        }
    }
}
