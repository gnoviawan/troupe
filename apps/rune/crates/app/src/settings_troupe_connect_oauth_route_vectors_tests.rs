//! Differential check for where a web GitHub sign-in may return (#3012, P1.3l), from 67e59a931
//! (#2866): a self-hosted `troupe-server` page is not a page the Connect worker redirects back
//! to, so it signs in with the poll flow. Rune's `oauth_redirect_returns_to` mirrors the worker's
//! `isAllowedOAuthRedirect` (`infra/connect/src/oauth.ts`); a page it wrongly allows would send
//! the session to an address that never receives it, and a lookalike it allows would be worse.
//!
//! `settings_troupe_connect_oauth_route_vectors.json` holds URL parts and the combinations the
//! worker's own function allows, written by `scripts/quality/oauth-redirect-vectors.ts` (Bun).
//! This test builds every combination from the parts and checks Rune allows exactly the listed
//! ones.

use std::collections::BTreeSet;

use serde::Deserialize;

use crate::settings_troupe_connect_oauth_route::{
    DEFAULT_APP_PUBLIC_URL, OAuthSignInRoute, oauth_redirect_returns_to, oauth_sign_in_route,
};

#[derive(Deserialize)]
struct Vectors {
    schemes: Vec<String>,
    userinfo: Vec<String>,
    hosts: Vec<String>,
    ports: Vec<String>,
    paths: Vec<String>,
    apps: Vec<String>,
    total: usize,
    allowed: Vec<(String, String, bool)>,
}

fn vectors() -> Vectors {
    serde_json::from_str(include_str!(
        "settings_troupe_connect_oauth_route_vectors.json"
    ))
    .expect("the vectors")
}

/// Every combination of the parts, in the generator's order.
fn combinations(v: &Vectors) -> Vec<(String, String, bool)> {
    let mut out = Vec::new();
    for app in &v.apps {
        for dev in [false, true] {
            for scheme in &v.schemes {
                for user in &v.userinfo {
                    for host in &v.hosts {
                        for port in &v.ports {
                            for path in &v.paths {
                                out.push((
                                    format!("{scheme}://{user}{host}{port}{path}"),
                                    app.clone(),
                                    dev,
                                ));
                            }
                        }
                    }
                }
            }
        }
    }
    out
}

#[test]
fn rune_allows_exactly_the_returns_the_connect_worker_allows() {
    let v = vectors();
    let all = combinations(&v);
    // The generator's fixed count: a fixture emptied or shrunk consistently (parts and total
    // together) would otherwise pass while checking fewer cases, or none.
    assert_eq!(
        all.len(),
        54_000,
        "the fixture covers the generator's combinations"
    );
    assert_eq!(all.len(), v.total, "the parts build the total");
    assert!(!v.allowed.is_empty(), "the fixture lists allowed returns");
    // Lengths alone miss a part repeated in place of another (the replaced part's cases leave
    // the domain) and an allowed return outside the domain (never compared).
    let generated: BTreeSet<&(String, String, bool)> = all.iter().collect();
    assert_eq!(
        generated.len(),
        all.len(),
        "every generated combination is distinct"
    );
    assert!(
        v.allowed.iter().all(|case| generated.contains(case)),
        "every allowed return is a generated combination"
    );
    let allowed: BTreeSet<&(String, String, bool)> = v.allowed.iter().collect();
    let differ: Vec<String> = all
        .iter()
        .filter(|case| {
            oauth_redirect_returns_to(&case.0, &case.1, case.2) != allowed.contains(case)
        })
        .map(|(page, app, dev)| {
            format!(
                "{page} (app {app:?}, dev {dev}): worker {}",
                allowed.contains(&(page.clone(), app.clone(), *dev))
            )
        })
        .collect();
    assert!(
        differ.is_empty(),
        "{} of {} differ, e.g. {:?}",
        differ.len(),
        all.len(),
        &differ[..differ.len().min(5)]
    );
}

/// Every app value is checked, blank and invalid ones included.
#[test]
fn a_web_page_redirects_exactly_where_the_worker_returns_and_native_always_polls() {
    let v = vectors();
    let allowed: BTreeSet<&(String, String, bool)> = v.allowed.iter().collect();
    for (page, app, dev) in &combinations(&v) {
        // The route puts the default app in for a blank one, so the worker's answer for a blank
        // app is its answer for the default app; any other app, valid or not, passes as is.
        let worker_app = if app.trim().is_empty() {
            DEFAULT_APP_PUBLIC_URL
        } else {
            app.as_str()
        };
        let expected = if allowed.contains(&(page.clone(), worker_app.to_owned(), *dev)) {
            OAuthSignInRoute::Redirect
        } else {
            OAuthSignInRoute::Poll
        };
        assert_eq!(
            oauth_sign_in_route(true, Some(page), Some(app), *dev),
            expected,
            "{page} with {app}"
        );
        assert_eq!(
            oauth_sign_in_route(false, Some(page), Some(app), *dev),
            OAuthSignInRoute::Poll,
            "{page} natively"
        );
    }
}
