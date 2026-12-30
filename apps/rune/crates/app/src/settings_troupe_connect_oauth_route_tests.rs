//! Which way a GitHub sign-in runs (React `web-oauth.test.ts`): a self-hosted page polls, the
//! app address and loopback dev redirect, native always polls.

use crate::remote_access_setup::sign_in_leaves_page;
use crate::settings_troupe_connect_oauth_route::{
    DEFAULT_APP_PUBLIC_URL, OAuthSignInRoute, oauth_redirect_returns_to, oauth_sign_in_route,
};

const APP: &str = "https://app.usetroupe.dev";

#[test]
fn connect_redirects_back_only_to_its_app_address() {
    assert!(oauth_redirect_returns_to("https://app.usetroupe.dev/", APP, false));
    assert!(oauth_redirect_returns_to("https://app.usetroupe.dev/c/host-1?x=1", APP, false));
    assert!(!oauth_redirect_returns_to("https://termul.example.com/", APP, false));
    assert!(!oauth_redirect_returns_to("https://app.usetroupe.dev.evil.test/", APP, false));
    assert!(!oauth_redirect_returns_to("http://app.usetroupe.dev/", APP, false));
}

#[test]
fn an_app_address_with_a_base_path_takes_only_pages_under_it() {
    let app = "https://example.test/troupe/";
    assert!(oauth_redirect_returns_to("https://example.test/troupe", app, false));
    assert!(oauth_redirect_returns_to("https://example.test/troupe/c/1", app, false));
    assert!(!oauth_redirect_returns_to("https://example.test/other", app, false));
    assert!(!oauth_redirect_returns_to("https://example.test/trouper", app, false));
}

#[test]
fn loopback_pages_redirect_only_with_dev_auth_or_a_loopback_app() {
    assert!(!oauth_redirect_returns_to("http://localhost:5173/", APP, false));
    assert!(oauth_redirect_returns_to("http://localhost:5173/", APP, true));
    assert!(oauth_redirect_returns_to("http://127.0.0.1:3000/", "http://localhost:5173", false));
    assert!(oauth_redirect_returns_to("http://[::1]:3000/", "http://localhost:5173", false));
    // The worker allows loopback over http only.
    assert!(!oauth_redirect_returns_to("https://localhost:5173/", APP, true));
}

#[test]
fn unsafe_or_unreadable_pages_never_redirect() {
    for page in [
        "not a url",
        "ftp://app.usetroupe.dev/",
        "https://user:pw@app.usetroupe.dev/",
        "https://app.usetroupe.dev/\\evil",
        "https://app.usetroupe.dev//evil.test/",
    ] {
        assert!(!oauth_redirect_returns_to(page, APP, false), "{page}");
    }
    assert!(!oauth_redirect_returns_to("https://app.usetroupe.dev/", "not a url", false));
}

#[test]
fn native_always_polls() {
    let route = oauth_sign_in_route(false, Some("https://app.usetroupe.dev/"), Some(APP), false);
    assert_eq!(route, OAuthSignInRoute::Poll);
    assert_eq!(oauth_sign_in_route(false, None, None, true), OAuthSignInRoute::Poll);
}

#[test]
fn web_on_a_self_hosted_server_polls_and_on_the_app_redirects() {
    let self_hosted = oauth_sign_in_route(true, Some("https://termul.example.com/"), Some(APP), false);
    assert_eq!(self_hosted, OAuthSignInRoute::Poll);
    let app = oauth_sign_in_route(true, Some("https://app.usetroupe.dev/"), Some(APP), false);
    assert_eq!(app, OAuthSignInRoute::Redirect);
    // No meta yet: the hosted app address stands in.
    assert_eq!(DEFAULT_APP_PUBLIC_URL, APP);
    assert_eq!(
        oauth_sign_in_route(true, Some("https://app.usetroupe.dev/"), None, false),
        OAuthSignInRoute::Redirect
    );
    assert_eq!(
        oauth_sign_in_route(true, Some("https://app.usetroupe.dev/"), Some("  "), false),
        OAuthSignInRoute::Redirect
    );
    // A self-hosted Connect server's own app address.
    assert_eq!(
        oauth_sign_in_route(true, Some("https://app.example.org/"), Some("https://app.example.org"), false),
        OAuthSignInRoute::Redirect
    );
    // No page address at all: poll, which always works.
    assert_eq!(oauth_sign_in_route(true, None, Some(APP), false), OAuthSignInRoute::Poll);
}

#[test]
fn only_a_web_redirect_remembers_the_setup_flow_across_the_page_change() {
    assert!(sign_in_leaves_page(true, false, OAuthSignInRoute::Redirect));
    assert!(!sign_in_leaves_page(true, false, OAuthSignInRoute::Poll));
    assert!(!sign_in_leaves_page(true, true, OAuthSignInRoute::Redirect));
    assert!(!sign_in_leaves_page(false, false, OAuthSignInRoute::Redirect));
}
