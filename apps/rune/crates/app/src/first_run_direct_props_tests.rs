//! Properties for a server opened through its own address (#3012, P1.3f), from 93657eff2
//! (#2919): the page is the server only when its origin is the server's base URL origin and not
//! Connect's web app, and only then may the token screen open the fleet's host straight away.
//!
//! Origins are generated as (scheme, host, port) and written in forms that name the same origin
//! (letter case, an explicit default port, a path, a query) or a lookalike (a userinfo prefix, a
//! sub-domain, another port or scheme). The oracle compares the parts, apart from the `url`
//! crate the code uses.

use model::connect::FleetHostRecord;
use proptest::prelude::*;
use proptest::sample::select;

use crate::first_run_direct::{DirectOpen, decide, is_direct_origin};

/// An origin: scheme, lower-case host, port (`None`: the scheme's default).
#[derive(Clone, Debug, PartialEq)]
struct Origin {
    scheme: &'static str,
    host: &'static str,
    port: Option<u16>,
}

impl Origin {
    fn effective_port(&self) -> u16 {
        self.port
            .unwrap_or(if self.scheme == "https" { 443 } else { 80 })
    }

    fn same(&self, other: &Origin) -> bool {
        self.scheme == other.scheme
            && self.host == other.host
            && self.effective_port() == other.effective_port()
    }
}

fn origin() -> impl Strategy<Value = Origin> {
    (
        select(&["https", "http"][..]),
        select(
            &[
                "troupe.example.com",
                "example.com",
                "a.troupe.example.com",
                "app.usetroupe.dev",
                "10.0.0.2",
            ][..],
        ),
        select(&[None, Some(443), Some(80), Some(8443)][..]),
    )
        .prop_map(|(scheme, host, port)| Origin { scheme, host, port })
}

/// How a URL naming an origin is written.
#[derive(Clone, Copy, Debug)]
struct Form {
    upper: bool,
    explicit_default_port: bool,
    tail: &'static str,
}

fn form() -> impl Strategy<Value = Form> {
    (
        any::<bool>(),
        any::<bool>(),
        select(&["", "/", "/chat/1", "/?a=1", "/#x"][..]),
    )
        .prop_map(|(upper, explicit_default_port, tail)| Form {
            upper,
            explicit_default_port,
            tail,
        })
}

/// `origin` written in `form`: the same origin whatever the form.
fn write(origin: &Origin, form: Form) -> String {
    let port = match origin.port {
        Some(port) => format!(":{port}"),
        None if form.explicit_default_port => format!(":{}", origin.effective_port()),
        None => String::new(),
    };
    let head = format!("{}://{}{port}", origin.scheme, origin.host);
    let head = if form.upper {
        head.to_uppercase()
    } else {
        head
    };
    format!("{head}{}", form.tail)
}

fn host(id: &str) -> FleetHostRecord {
    serde_json::from_value(
        serde_json::json!({ "hostId": id, "displayName": id, "publicSpki": "k" }),
    )
    .expect("a fleet record")
}

proptest! {
    /// The page is the server exactly when its origin is the base URL's (however either is
    /// written) and is not the Connect web app's origin (the default one when none is set).
    #[test]
    fn the_page_is_the_server_only_on_its_own_origin(
        base in origin(),
        page in origin(),
        app in proptest::option::of(origin()),
        (base_form, page_form, app_form) in (form(), form(), form()),
        blank_app in any::<bool>(),
    ) {
        let app_url = app.as_ref().map(|a| write(a, app_form));
        let app_arg = if blank_app { Some("  ") } else { app_url.as_deref() };
        let app_origin = match (blank_app, &app) {
            (false, Some(app)) => app.clone(),
            _ => Origin { scheme: "https", host: "app.usetroupe.dev", port: None },
        };
        let page_origin = write(&page, Form { tail: "", ..page_form });
        let expected = base.same(&page) && !page.same(&app_origin);
        prop_assert_eq!(
            is_direct_origin(&write(&base, base_form), Some(&page_origin), app_arg),
            expected,
            "base {:?}, page {:?}, app {:?}", base, page, app_arg
        );
    }

    /// A URL that only looks like the base URL's origin (a userinfo prefix, a sub-domain, a
    /// suffix, another port or scheme) is not it.
    #[test]
    fn a_lookalike_origin_is_not_the_server(
        page in select(&[
            "https://troupe.example.com@evil.example",
            "https://evil.troupe.example.com",
            "https://troupe.example.com.evil.example",
            "https://troupe.example.com:8443",
            "http://troupe.example.com",
        ][..]),
    ) {
        prop_assert!(!is_direct_origin("https://troupe.example.com/", Some(page), None), "{}", page);
    }

    /// No page origin (native) is never direct, and the decision opens a host only on a direct
    /// page, signed in, with `/health`'s host id in the fleet; a direct page otherwise shows this
    /// computer, and any other page the lobby.
    #[test]
    fn the_token_screen_opens_a_host_only_when_everything_agrees(
        direct in any::<bool>(),
        host_id in proptest::option::of(select(&["h1", "h2"][..])),
        signed_in in any::<bool>(),
        fleet in proptest::sample::subsequence(&["h1", "h3"][..], 0..=2),
        base in origin(),
    ) {
        let base_url = write(&base, Form { upper: false, explicit_default_port: false, tail: "/" });
        prop_assert!(!is_direct_origin(&base_url, None, None), "no page origin");
        let fleet: Vec<FleetHostRecord> = fleet.iter().map(|id| host(id)).collect();
        let expected = match (direct, host_id) {
            (false, _) => DirectOpen::Lobby,
            (true, Some(id)) if signed_in && fleet.iter().any(|h| h.host_id == id) => DirectOpen::Open(id.to_owned()),
            (true, _) => DirectOpen::ThisComputer,
        };
        prop_assert_eq!(decide(direct, host_id, signed_in, &fleet), expected);
    }

    /// Connect's web app is never the server, even when the base URL is its own origin: with the
    /// app URL given, blank or absent (then the default one). The property above rarely makes the
    /// base, the page and the app one origin.
    #[test]
    fn the_connect_web_app_is_never_the_server(
        (base_form, page_form) in (form(), form()),
        app in select(&[AppUrl::Given, AppUrl::Blank, AppUrl::Absent][..]),
        given in origin(),
    ) {
        let app_origin = match app {
            AppUrl::Given => given.clone(),
            AppUrl::Blank | AppUrl::Absent => Origin { scheme: "https", host: "app.usetroupe.dev", port: None },
        };
        let app_url = write(&given, base_form);
        let app_arg = match app {
            AppUrl::Given => Some(app_url.as_str()),
            AppUrl::Blank => Some(""),
            AppUrl::Absent => None,
        };
        let page = write(&app_origin, Form { tail: "", ..page_form });
        prop_assert!(!is_direct_origin(&write(&app_origin, base_form), Some(&page), app_arg), "{} with {:?}", page, app_arg);
    }
}

#[derive(Clone, Copy, Debug)]
enum AppUrl {
    Given,
    Blank,
    Absent,
}
