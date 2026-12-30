//! Which way a GitHub sign-in to Troupe Connect runs (React `web-oauth.ts`).
//!
//! The Connect worker sends a web sign-in's session back (`#connect_session=`) only to its own
//! app address or, on a loopback app or with dev auth, to a loopback page
//! (`isAllowedOAuthRedirect` in `infra/connect/src/oauth.ts`). Any other page, a self-hosted
//! `troupe-server` such as `https://troupe.example.com`, would end up signed in on the app
//! address instead, so it signs in with the poll flow as native Rune does: GitHub opens in a new
//! tab and this page polls for the session.

use url::Url;

/// The hosted web app, Connect's app address when its meta has not loaded.
pub(crate) const DEFAULT_APP_PUBLIC_URL: &str = "https://app.usetroupe.dev";

/// How a GitHub sign-in runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum OAuthSignInRoute {
    /// The page leaves for GitHub and Connect redirects back with the session in the fragment.
    Redirect,
    /// `POST /v1/auth/poll`, GitHub in a browser (tab), then poll for the session.
    Poll,
}

fn is_loopback_host(host: &str) -> bool {
    matches!(host.to_ascii_lowercase().as_str(), "localhost" | "127.0.0.1" | "[::1]")
}

fn host_of(url: &Url) -> String {
    match url.host() {
        Some(url::Host::Ipv6(addr)) => format!("[{addr}]"),
        Some(host) => host.to_string(),
        None => String::new(),
    }
}

/// True when the Connect worker would redirect a GitHub sign-in back to `page_href`; mirrors
/// the worker's `isAllowedOAuthRedirect`.
pub(crate) fn oauth_redirect_returns_to(page_href: &str, app_public_url: &str, dev_auth: bool) -> bool {
    if page_href.contains('\\') {
        return false;
    }
    let Ok(page) = Url::parse(page_href) else {
        return false;
    };
    if !matches!(page.scheme(), "http" | "https") || !page.has_host() {
        return false;
    }
    if !page.username().is_empty() || page.password().is_some() || page.path().starts_with("//") {
        return false;
    }
    let mut app_is_loopback = false;
    if let Ok(app) = Url::parse(app_public_url)
        && matches!(app.scheme(), "http" | "https")
        && app.has_host()
    {
        app_is_loopback = is_loopback_host(&host_of(&app));
        if page.origin() == app.origin() {
            let base = app.path().trim_end_matches('/');
            let path = page.path();
            if base.is_empty() || path == base || path.starts_with(&format!("{base}/")) {
                return true;
            }
        }
    }
    (dev_auth || app_is_loopback) && page.scheme() == "http" && is_loopback_host(&host_of(&page))
}

/// The route a sign-in takes. Native always polls (the system browser has no page to return
/// to); web redirects only when Connect returns to this page (`page_href`), else polls.
pub(crate) fn oauth_sign_in_route(
    is_web: bool,
    page_href: Option<&str>,
    app_public_url: Option<&str>,
    dev_auth: bool,
) -> OAuthSignInRoute {
    if !is_web {
        return OAuthSignInRoute::Poll;
    }
    let app = app_public_url.filter(|u| !u.trim().is_empty()).unwrap_or(DEFAULT_APP_PUBLIC_URL);
    match page_href {
        Some(href) if oauth_redirect_returns_to(href, app, dev_auth) => OAuthSignInRoute::Redirect,
        _ => OAuthSignInRoute::Poll,
    }
}

/// This page's address on web (`location.href`); `None` natively.
pub(crate) fn current_page_href() -> Option<String> {
    #[cfg(target_arch = "wasm32")]
    {
        web_sys::window().and_then(|w| w.location().href().ok())
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        None
    }
}
