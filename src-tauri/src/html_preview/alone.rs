//! A web page that a crew member made, alone in a tab of a browser.
//!
//! An AI wrote it, and a stranger's mail may have told it what to write. So the
//! page may run its own scripts and reaches nothing: no file beside it, no
//! address, no other page, and nothing of the app or its origin. It is named by
//! the id and the mark of its row (`crate::crew::made`), never by a path.
//!
//! No policy stops a call (WebRTC). A header does in some browsers, and only
//! there the page may run its scripts ([`holds_calls`]). Everywhere else it is
//! shown without them and without what reaches out by itself ([`tamed`]), and the
//! frame says so when it needs some.
//!
//! The tab shows a frame of ours without a script, and the page is in an `iframe`
//! of that. The policy of the page itself ([`page_csp`]) stops all it could load.
//! It cannot stop a page that leads its own tab elsewhere, with what is in it as
//! the address. The policy of the frame around it does, since it names the only
//! address that may stand in the frame. It also keeps the page from the opener
//! and the address of the tab.
//!
//! A link is good for [`LIVES`] and for the browser that opens it first: that one
//! gets a cookie, and another one with the same link is refused. The page is read
//! anew each time, so a row that is gone or stands for other bytes shows nothing.
//!
//! Nothing here is shared with the preview of Code but the start of the address.

use std::collections::HashMap;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use axum::extract::Path;
use axum::http::{header, HeaderMap, HeaderName, HeaderValue, Method, StatusCode};
use axum::response::{IntoResponse, Response};
use parking_lot::Mutex;
use regex::bytes::Regex;

use crate::canvas::static_server::generate_token;
use crate::crew::made::{hand_out, Handed, Wanted};
use crate::media_bytes::{MediaErrorCode, MediaReadError};

/// Where the pages are. A token of the other previews is never called so.
const PLACE: &str = "/preview/alone";
/// How long a link can be opened, and how long the browser that did can load it
/// again.
pub(crate) const LIVES: Duration = Duration::from_secs(10 * 60);
/// One more than these and the oldest goes.
const MAX_PAGES: usize = 32;
pub(crate) const MAX_PAGE_BYTES: u64 = 10 * 1024 * 1024;
const COOKIE: &str = "troupe-page";

/// What the page may do: run what is written in it, when `runs`, and draw what it
/// carries. Without `allow-same-origin` it has an origin of its own, with no
/// storage and no service worker. Forms, pop-ups, dialogs, downloads and other
/// tabs are closed by what `sandbox` does not allow.
fn page_csp(runs: bool) -> String {
    let (sandbox, scripts) = if runs {
        ("sandbox allow-scripts", "'unsafe-inline' 'unsafe-eval'")
    } else {
        ("sandbox", "'none'")
    };
    format!(
        "{sandbox}; default-src 'none'; script-src {scripts}; \
         style-src 'unsafe-inline'; img-src data: blob:; font-src data:; \
         media-src data: blob:; connect-src 'none'; worker-src 'none'; \
         frame-src 'none'; object-src 'none'; base-uri 'none'; form-action 'none'; \
         frame-ancestors 'self'; webrtc 'block'"
    )
}

/// `Connection-Allowlist`: the page reaches no address, also not with a call.
const PAGE_REACHES: &str = "()";
/// The first Chrome that knows [`PAGE_REACHES`].
const HOLDS_CALLS_SINCE: u32 = 152;

/// Whether the browser that asks holds back calls. Only Chrome and those built on
/// it do, and they say "Chrome/152" as a word of its own. On an iPhone Chrome is
/// another browser, "CriOS". The one inside another app of Android ("wv") was
/// never measured, so it counts as one that doesn't.
fn holds_calls(headers: &HeaderMap) -> bool {
    let agent = headers.get(header::USER_AGENT);
    let agent = agent.and_then(|agent| agent.to_str().ok());
    let agent = agent.unwrap_or_default();
    if agent.contains("; wv)") {
        return false;
    }
    let mut words = agent.split(' ');
    let version = words.find_map(|word| word.strip_prefix("Chrome/"));
    let major = version.and_then(|version| version.split('.').next()?.parse::<u32>().ok());
    major.is_some_and(|major| major >= HOLDS_CALLS_SINCE)
}

/// The page without what tells a name to a stranger with no script, which no
/// policy covers. A `<link>` can look up or call an address, and a `<meta>` can
/// let every link of the page do so: both become comments, up to their `>`. The
/// page in a `srcdoc` could write them in other letters, so it is not read. A
/// browser may call the address of a link when the pointer is over it, so a link
/// has none ([`leads_out`]), and nothing moves one there (`attributeName`).
/// `page` has to be served as UTF-8, or these bytes may be other letters.
fn tamed(mut page: Vec<u8>) -> Vec<u8> {
    let words: [(&[u8], usize, u8); 5] = [
        (b"<link", 1, b'!'),
        (b"<meta", 1, b'!'),
        (b"srcdoc", 4, b'0'),
        (b"attributename", 9, b'_'),
        (HREF, 2, b'_'),
    ];
    for (word, at, with) in words {
        for start in 0..page.len() {
            let (here, after) = page[start..].split_at(word.len().min(page.len() - start));
            if here.eq_ignore_ascii_case(word) && (word != HREF || leads_out(after)) {
                page[start + at] = with;
            }
        }
    }
    page
}

const HREF: &[u8] = b"href";

/// Whether an `href` with `after` behind it is an address outside of the page. A
/// place in the page and a picture that the page carries are not.
fn leads_out(after: &[u8]) -> bool {
    let Some(value) = after.trim_ascii_start().strip_prefix(b"=") else {
        return false;
    };
    let value = value.trim_ascii_start();
    let value = match value {
        [b'"' | b'\'', value @ ..] => value,
        value => value,
    };
    let carried = value.get(..5);
    !value.starts_with(b"#") && !carried.is_some_and(|is| is.eq_ignore_ascii_case(b"data:"))
}

/// Whether the page has something in it that only runs as a script.
fn needs_scripts(page: &[u8]) -> bool {
    static NEEDS: OnceLock<Regex> = OnceLock::new();
    let needs = NEEDS.get_or_init(|| {
        let what = r#"(?i-u)<script|javascript:|<[a-z][^>]*[\s"'/]on[a-z]{3,}\s*="#;
        Regex::new(what).expect("the pattern is a constant")
    });
    needs.is_match(page)
}

const SAID_CSP: &str =
    "sandbox; default-src 'none'; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'";

const OVER: &str = "This link is no longer good. Open the page again in Troupe.";
const ELSEWHERE: &str =
    "This link was opened in another browser. Open the page in Troupe on this device.";
const OTHER_LETTERS: &str =
    "This browser can't show this page safely, because of the way its letters \
     are written. Choose \"Save a copy\" in Troupe instead.";
const NOT_ALL_WORKS: &str =
    "Parts of this page may not work here. This browser can't keep a page off \
     the internet. Chrome and Edge on a computer can.";

/// Which page, and the address of this host as the client that asks knows it.
pub(crate) struct Asked {
    pub id: String,
    pub item: Option<u32>,
    pub mark: String,
    pub origin: String,
}

#[derive(Clone)]
struct Page {
    id: String,
    item: Option<u32>,
    mark: String,
    name: String,
    /// As the policy of the frame names it.
    origin: String,
    /// What the browser got that opened it first.
    claim: Option<String>,
    until: Instant,
}

/// Why a link shows nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Shut {
    Over,
    Elsewhere,
}

#[derive(Default)]
pub(crate) struct Pages {
    by_token: Mutex<HashMap<String, Page>>,
}

pub(crate) fn pages() -> &'static Pages {
    static PAGES: OnceLock<Pages> = OnceLock::new();
    PAGES.get_or_init(Pages::default)
}

impl Pages {
    fn add(&self, token: String, page: Page, now: Instant) {
        let mut pages = self.by_token.lock();
        pages.retain(|_, page| now < page.until);
        if pages.len() >= MAX_PAGES {
            let oldest = pages.iter().min_by_key(|(_, page)| page.until);
            if let Some(oldest) = oldest.map(|(token, _)| token.clone()) {
                pages.remove(&oldest);
            }
        }
        pages.insert(token, page);
    }

    /// The page for the browser that shows `cookie`, and its claim. The first one
    /// to come has none and gets it.
    fn enter(
        &self,
        token: &str,
        cookie: Option<&str>,
        now: Instant,
    ) -> Result<(Page, String), Shut> {
        let mut pages = self.by_token.lock();
        let page = pages.get_mut(token).filter(|page| now < page.until);
        let page = page.ok_or(Shut::Over)?;
        let claim = match page.claim.clone() {
            Some(claim) if cookie == Some(claim.as_str()) => claim,
            Some(_) => return Err(Shut::Elsewhere),
            None => {
                let claim = generate_token().map_err(|_| Shut::Over)?;
                page.claim = Some(claim.clone());
                page.until = now + LIVES;
                claim
            }
        };
        Ok((page.clone(), claim))
    }

    /// The page that stands in the frame which [`Self::enter`] gave out.
    fn framed(&self, token: &str, claim: &str, now: Instant) -> Option<Page> {
        let pages = self.by_token.lock();
        let page = pages.get(token).filter(|page| now < page.until)?;
        (page.claim.as_deref() == Some(claim)).then(|| page.clone())
    }

    /// Ends every link, as `super::Registry::close_all` does.
    pub fn close_all(&self) -> usize {
        std::mem::take(&mut *self.by_token.lock()).len()
    }
}

/// A link for one page: the path of it on this host.
pub(crate) async fn open(asked: Asked) -> Result<String, MediaReadError> {
    // A frame that could go to any page of this host would show the app in it.
    let origin = nameable(&asked.origin).ok_or_else(|| {
        MediaReadError::new(
            MediaErrorCode::UnsupportedMedia,
            "a web page cannot be shown at this address",
        )
    })?;
    let mut page = Page {
        id: asked.id,
        item: asked.item,
        mark: asked.mark,
        name: String::new(),
        origin,
        claim: None,
        until: Instant::now() + LIVES,
    };
    // Its bytes are only looked at, so that what is wrong is told in the app and
    // not in a tab.
    page.name = read(&page, 1).await?.0;
    let token = generate_token()
        .map_err(|_| MediaReadError::new(MediaErrorCode::ReadError, "no token for the page"))?;
    let path = format!("{PLACE}/{token}/");
    pages().add(token, page, Instant::now());
    Ok(path)
}

/// The name of the page and its bytes, up to `length` of them.
async fn read(page: &Page, length: u64) -> Result<(String, Vec<u8>), MediaReadError> {
    let not_found = || MediaReadError::new(MediaErrorCode::NotFound, "file not found");
    let crew = crate::crew::installed().ok_or_else(not_found)?;
    let name = crew.made_page(&page.id, page.item)?;
    let wanted = Wanted {
        id: page.id.clone(),
        item: page.item,
        mark: Some(page.mark.clone()),
        offset: 0,
        length,
    };
    match hand_out(&crew, wanted).await? {
        Handed::Bytes(window) if window.size > MAX_PAGE_BYTES => {
            Err(MediaReadError::over(MAX_PAGE_BYTES, window.size))
        }
        Handed::Bytes(window) => Ok((name, window.bytes)),
        Handed::Items(_) => Err(not_found()),
    }
}

/// `origin` as a policy may name it: `http(s)://host[:port]`. An address in
/// brackets has no form there.
fn nameable(origin: &str) -> Option<String> {
    let url = url::Url::parse(origin).ok()?;
    let is_plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_');
    let host = url.host_str().filter(|host| host.chars().all(is_plain))?;
    if !matches!(url.scheme(), "http" | "https") {
        return None;
    }
    let port = url.port().map(|port| format!(":{port}"));
    Some(format!(
        "{}://{host}{}",
        url.scheme(),
        port.unwrap_or_default()
    ))
}

/// `GET /preview/alone/<token>/`: the frame, for the browser that comes first.
pub(crate) async fn serve_frame(
    method: Method,
    headers: HeaderMap,
    Path(token): Path<String>,
) -> Response {
    // `HEAD` would take the link from the browser it is for.
    if method != Method::GET {
        return said(StatusCode::METHOD_NOT_ALLOWED, OVER);
    }
    match pages().enter(&token, cookie(&headers), Instant::now()) {
        Ok((page, claim)) => {
            let runs = holds_calls(&headers);
            // Why the page cannot be read is said in the frame.
            let misses = !runs
                && read(&page, MAX_PAGE_BYTES)
                    .await
                    .is_ok_and(|(_, bytes)| needs_scripts(&bytes));
            frame(&page, &token, &claim, runs, misses)
        }
        Err(shut) => {
            log::info!("[html-preview] a page alone is not shown: {shut:?}");
            match shut {
                Shut::Over => said(StatusCode::NOT_FOUND, OVER),
                Shut::Elsewhere => said(StatusCode::FORBIDDEN, ELSEWHERE),
            }
        }
    }
}

/// `GET /preview/alone/<token>/<claim>`: the page itself, in that frame and
/// nowhere else.
pub(crate) async fn serve_page(
    method: Method,
    headers: HeaderMap,
    Path((token, claim)): Path<(String, String)>,
) -> Response {
    if method != Method::GET {
        return said(StatusCode::METHOD_NOT_ALLOWED, OVER);
    }
    // Browsers say what they load it for, over plain `http` only to this computer.
    let loaded_for = headers.get("sec-fetch-dest");
    if loaded_for.is_some_and(|dest| dest != "iframe") {
        return said(StatusCode::FORBIDDEN, OVER);
    }
    let Some(page) = pages().framed(&token, &claim, Instant::now()) else {
        return said(StatusCode::NOT_FOUND, OVER);
    };
    match read(&page, MAX_PAGE_BYTES).await {
        Ok((_, bytes)) => {
            // Only the page itself can say which other letters it is in.
            let is_utf8 = std::str::from_utf8(&bytes).is_ok();
            let runs = holds_calls(&headers);
            if !runs && !is_utf8 {
                return said(StatusCode::UNSUPPORTED_MEDIA_TYPE, OTHER_LETTERS);
            }
            let bytes = if runs { bytes } else { tamed(bytes) };
            let html = if is_utf8 { UTF8 } else { "text/html" };
            let reaches = HeaderName::from_static("connection-allowlist");
            let mut page = (typed(html), bytes).into_response();
            let headers = page.headers_mut();
            headers.insert(reaches, HeaderValue::from_static(PAGE_REACHES));
            guarded(page, &page_csp(runs))
        }
        Err(error) => {
            log::info!(
                "[html-preview] a page alone is not shown: {}",
                error.code.as_str()
            );
            let (status, words) = trouble(error.code);
            said(status, words)
        }
    }
}

const UTF8: &str = "text/html; charset=utf-8";

fn typed(html: &'static str) -> [(HeaderName, HeaderValue); 1] {
    [(header::CONTENT_TYPE, HeaderValue::from_static(html))]
}

fn trouble(code: MediaErrorCode) -> (StatusCode, &'static str) {
    match code {
        MediaErrorCode::CrewFileChanged => (
            StatusCode::CONFLICT,
            "This page has changed since. Open it again in Troupe.",
        ),
        MediaErrorCode::NotFound | MediaErrorCode::UnsupportedMedia => {
            (StatusCode::NOT_FOUND, "This page is not there any more.")
        }
        MediaErrorCode::FileTooLarge => (
            StatusCode::PAYLOAD_TOO_LARGE,
            "This page is too big to show.",
        ),
        _ => (
            StatusCode::SERVICE_UNAVAILABLE,
            "Your computer can't reach this page right now.",
        ),
    }
}

/// The claim this browser got for this link. The cookie is only sent below it.
fn cookie(headers: &HeaderMap) -> Option<&str> {
    let all = headers.get_all(header::COOKIE).iter();
    let mut pairs = all.filter_map(|line| line.to_str().ok()).flat_map(|line| {
        let pairs = line.split(';');
        pairs.filter_map(|pair| pair.trim().split_once('='))
    });
    pairs
        .find(|(name, _)| *name == COOKIE)
        .map(|(_, claim)| claim)
}

/// The frame of ours. The page in it runs its scripts when it `runs`, and one line
/// over it says when it `misses` them.
fn frame(page: &Page, token: &str, claim: &str, runs: bool, misses: bool) -> Response {
    let name = escaped(&page.name);
    let may = if runs { "allow-scripts" } else { "" };
    let line = if misses {
        format!("<p role=\"note\">{NOT_ALL_WORKS}</p>")
    } else {
        String::new()
    };
    let body = format!(
        "<!doctype html><html><head><meta charset=\"utf-8\">\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\
         <title>{name}</title><style>html,body{{margin:0;height:100%}}\
         body{{display:flex;flex-direction:column}}\
         p{{margin:0;padding:8px 16px;font:13px/18px system-ui,sans-serif;\
         color:#595959;background:#f5f5f5}}\
         @media (prefers-color-scheme:dark){{p{{color:#a3a3a3;background:#171717}}}}\
         iframe{{display:block;flex:1;min-height:0;width:100%;border:0}}</style></head>\
         <body>{line}<iframe sandbox=\"{may}\" src=\"{claim}\" title=\"{name}\"></iframe>\
         </body></html>"
    );
    let place = format!("{}{PLACE}/{token}/{claim}", page.origin);
    let csp = format!(
        "default-src 'none'; style-src 'unsafe-inline'; frame-src {place}; \
         base-uri 'none'; form-action 'none'; frame-ancestors 'none'"
    );
    let cookie = format!(
        "{COOKIE}={claim}; Path={PLACE}/{token}/; Max-Age={}; HttpOnly; SameSite=Lax",
        LIVES.as_secs()
    );
    let mut response = guarded((typed(UTF8), body).into_response(), &csp);
    let headers = response.headers_mut();
    // Whoever opened the tab is out of its reach, also without `noopener`.
    headers.insert(
        HeaderName::from_static("cross-origin-opener-policy"),
        HeaderValue::from_static("same-origin"),
    );
    if let Ok(cookie) = HeaderValue::from_str(&cookie) {
        headers.insert(header::SET_COOKIE, cookie);
    }
    response
}

/// A page of ours with one sentence.
fn said(status: StatusCode, words: &str) -> Response {
    let body = format!(
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\">\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\
         <title>Troupe</title><style>:root{{color-scheme:light dark}}\
         body{{margin:0;min-height:100vh;display:grid;place-items:center;\
         font:16px/1.5 system-ui,sans-serif}}p{{max-width:360px;padding:24px;\
         text-align:center}}</style></head><body><p>{words}</p></body></html>"
    );
    guarded((status, typed(UTF8), body).into_response(), SAID_CSP)
}

/// The headers of every answer here.
fn guarded(mut response: Response, csp: &str) -> Response {
    let headers = response.headers_mut();
    // Without its policy nothing goes out.
    let Ok(csp) = HeaderValue::from_str(csp) else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    headers.insert(header::CONTENT_SECURITY_POLICY, csp);
    for (name, value) in [
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        (header::CACHE_CONTROL, "no-store"),
        (header::REFERRER_POLICY, "no-referrer"),
        (header::X_DNS_PREFETCH_CONTROL, "off"),
    ] {
        headers.insert(name, HeaderValue::from_static(value));
    }
    headers.insert(
        HeaderName::from_static("cross-origin-resource-policy"),
        HeaderValue::from_static("same-origin"),
    );
    response
}

fn escaped(name: &str) -> String {
    name.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

#[cfg(test)]
#[path = "alone_tests.rs"]
mod tests;
