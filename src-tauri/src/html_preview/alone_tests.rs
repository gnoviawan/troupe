#![allow(clippy::unwrap_used, clippy::expect_used)]
//! What a page alone may do, who may open it, and what it answers when not. All
//! of it goes through the whole router, as a browser would.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use axum::body::{to_bytes, Body};
use axum::extract::ConnectInfo;
use axum::http::Request;
use serde_json::{json, Value};
use tower::ServiceExt;
use troupe_protocol::ws::CrewMadeFile;

use super::*;
use crate::acp::AcpManager;
use crate::crew::made::answer_for_test;
use crate::crew::{installed_for_test, test_member, MemberId};
use crate::web::auth::{WebAuth, WebAuthToken};
use crate::web::origin::OriginPolicy;
use crate::web::project_registry::ProjectRegistry;
use crate::web::router::router_with_static;
use crate::web::sink::WsRelaySink;

const HOST: &str = "https://troupe.example";
const PAGE: &str = "<!doctype html><h1>Menu</h1>";
const CHROME: &str = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) \
     Chrome/152.0.0.0 Safari/537.36";
const FIREFOX: &str = "Mozilla/5.0 (X11; Linux x86_64; rv:160.0) Gecko/20100101 Firefox/160.0";

struct Answer {
    status: StatusCode,
    headers: HeaderMap,
    body: Vec<u8>,
}

impl Answer {
    fn header(&self, name: &str) -> &str {
        let value = self.headers.get(name);
        value.map_or("", |value| value.to_str().unwrap())
    }

    fn text(&self) -> &str {
        std::str::from_utf8(&self.body).unwrap()
    }

    /// The cookie that a browser would send from now on.
    fn cookie(&self) -> String {
        let cookie = self.header("set-cookie").split(';').next();
        cookie.unwrap().to_string()
    }

    /// Where the frame has the page from, below the address of the frame.
    fn framed(&self) -> String {
        let after = self.text().split("src=\"").nth(1).unwrap();
        after.split('"').next().unwrap().to_string()
    }

    /// What the policy says of `what`.
    fn policy(&self, what: &str) -> Vec<&str> {
        let policy = self.header("content-security-policy").split(';');
        let mut rules = policy.map(|rule| rule.split_whitespace().collect::<Vec<_>>());
        let rule = rules.find(|rule| rule.first() == Some(&what));
        rule.map_or_else(Vec::new, |rule| rule[1..].to_vec())
    }
}

/// Asks from another computer, which may only look at this host.
async fn ask(request: axum::http::request::Builder, body: Body, token: Option<&str>) -> Answer {
    let files = tempfile::tempdir().unwrap();
    let app = router_with_static(
        Arc::new(AcpManager::new(vec![])),
        crate::web::test_pty_manager(),
        Arc::new(WsRelaySink::new()),
        Arc::new(ProjectRegistry::new()),
        files.path(),
        false,
        false,
        token.map(|token| Arc::new(WebAuth::new(WebAuthToken::new(token).unwrap()))),
        OriginPolicy::default(),
        None,
    );
    let peer = SocketAddr::from(([203, 0, 113, 1], 40_000));
    let request = request.extension(ConnectInfo(peer)).body(body).unwrap();
    let response = app.oneshot(request).await.unwrap();
    let (parts, body) = response.into_parts();
    Answer {
        status: parts.status,
        headers: parts.headers,
        body: to_bytes(body, usize::MAX).await.unwrap().to_vec(),
    }
}

/// Asks as Chrome does.
async fn get(path: &str, headers: &[(&str, &str)]) -> Answer {
    get_as(CHROME, path, headers).await
}

async fn get_as(browser: &str, path: &str, headers: &[(&str, &str)]) -> Answer {
    let request = Request::get(path).header("user-agent", browser);
    let request = headers.iter().fold(request, |request, (name, value)| {
        request.header(*name, *value)
    });
    ask(request, Body::empty(), None).await
}

/// The home folder of the new member `id`.
fn home(id: &str) -> PathBuf {
    let store = installed_for_test();
    let member = MemberId::parse(id).unwrap();
    store.upsert_member(test_member(id), None).unwrap();
    let hire = store.state().member(id).unwrap().created_at;
    store.set_member_chat(&member, hire, Some(id)).unwrap();
    store.homes().removable_home(&member).unwrap()
}

/// The row of the file `name` with `bytes`, which the new member `id` made.
fn made(id: &str, name: &str, bytes: &[u8]) -> (PathBuf, CrewMadeFile) {
    let path = home(id).join(name);
    std::fs::write(&path, bytes).unwrap();
    let mut rows = answer_for_test(
        &installed_for_test(),
        id,
        id,
        &format!("It is in `{name}`."),
    );
    assert_eq!(rows.len(), 1, "{rows:?}");
    (path, rows.remove(0))
}

/// Asks for a link to the page of `row`, as the app does.
async fn wants(row: &CrewMadeFile, origin: &str) -> Value {
    let asked = json!({ "id": row.id, "mark": row.mark, "origin": origin });
    let request = Request::post("/html-preview/alone").header("content-type", "application/json");
    let answer = ask(request, Body::from(asked.to_string()), None).await;
    assert_eq!(answer.status, StatusCode::OK);
    serde_json::from_slice(&answer.body).unwrap()
}

async fn link(row: &CrewMadeFile) -> String {
    let answer = wants(row, HOST).await;
    answer["data"]["path"].as_str().unwrap().to_string()
}

#[tokio::test]
async fn a_page_is_shown_in_a_frame_and_can_be_loaded_again() {
    let (_, row) = made("alone-shown", "Menu.html", PAGE.as_bytes());
    let link = link(&row).await;
    assert!(link.starts_with("/preview/alone/") && !link.contains("Menu"));

    let frame = get(&link, &[]).await;
    assert_eq!(frame.status, StatusCode::OK);
    assert!(frame.text().contains("<title>Menu.html</title>"));
    let page = get(&format!("{link}{}", frame.framed()), &[]).await;
    assert_eq!(page.status, StatusCode::OK);
    assert_eq!(page.header("content-type"), "text/html; charset=utf-8");
    assert_eq!(page.text(), PAGE);

    let again = get(&link, &[("cookie", &frame.cookie())]).await;
    assert_eq!(
        (again.status, again.framed()),
        (StatusCode::OK, frame.framed())
    );
}

/// A file beside it, `<base>`, a form, `fetch`, a worker, a frame of the app and
/// a picture with an address are all things that its policy has no source for.
#[tokio::test]
async fn a_page_runs_its_scripts_and_loads_nothing() {
    let (_, row) = made("alone-policy", "Menu.html", PAGE.as_bytes());
    let link = link(&row).await;
    let frame = get(&link, &[]).await;
    let page = get(&format!("{link}{}", frame.framed()), &[]).await;

    assert_eq!(page.policy("sandbox"), ["allow-scripts"]);
    assert_eq!(
        page.policy("script-src"),
        ["'unsafe-inline'", "'unsafe-eval'"]
    );
    for closed in [
        "default-src",
        "connect-src",
        "worker-src",
        "frame-src",
        "object-src",
        "base-uri",
        "form-action",
    ] {
        assert_eq!(page.policy(closed), ["'none'"], "{closed}");
    }
    for (what, sources) in [
        ("img-src", vec!["data:", "blob:"]),
        ("media-src", vec!["data:", "blob:"]),
        ("font-src", vec!["data:"]),
        ("style-src", vec!["'unsafe-inline'"]),
        ("frame-ancestors", vec!["'self'"]),
    ] {
        assert_eq!(page.policy(what), sources, "{what}");
    }
    // Calls go past the policy.
    assert_eq!(page.header("connection-allowlist"), "()");
    assert_eq!(page.header("access-control-allow-origin"), "");
    for answer in [&page, &frame] {
        assert_eq!(answer.header("x-content-type-options"), "nosniff");
        assert_eq!(answer.header("cache-control"), "no-store");
        assert_eq!(answer.header("referrer-policy"), "no-referrer");
        assert_eq!(answer.header("x-dns-prefetch-control"), "off");
        assert_eq!(answer.header("cross-origin-resource-policy"), "same-origin");
    }
}

/// Where calls get out the page may run nothing, and what plain HTML tells to a
/// stranger goes too.
#[tokio::test]
async fn a_page_runs_nothing_where_a_call_could_get_out() {
    let html = "<!doctype html><LINK rel=preconnect href=//a><meta charset=utf-8>\
        <iframe srcDoc='&lt;link>'></iframe><button ONCLICK = 'go()'>Größe</button>";
    let (_, row) = made("alone-still", "Menu.html", html.as_bytes());
    let link = link(&row).await;
    let frame = get_as(FIREFOX, &link, &[]).await;
    assert!(frame.text().contains("<iframe sandbox=\"\" src="));
    assert!(frame.text().contains("Chrome and Edge on a computer can."));

    let page = get_as(FIREFOX, &format!("{link}{}", frame.framed()), &[]).await;
    assert_eq!(page.header("content-type"), "text/html; charset=utf-8");
    let policy = page.header("content-security-policy");
    assert!(policy.starts_with("sandbox; "), "{policy}");
    for closed in ["default-src", "script-src", "connect-src", "frame-src"] {
        assert_eq!(page.policy(closed), ["'none'"], "{closed}");
    }
    assert_eq!(
        page.text(),
        "<!doctype html><!INK rel=preconnect href=//a><!eta charset=utf-8>\
         <iframe srcD0c='&lt;link>'></iframe><button ONCLICK = 'go()'>Größe</button>"
    );
}

/// A browser may call the address of a link when the pointer is over it.
#[test]
fn a_link_has_no_address_outside_of_the_page() {
    for (html, tamed_html) in [
        (
            "<a href=\"https://told-secret.example/\">Shop</a>",
            "<a hr_f=\"https://told-secret.example/\">Shop</a>",
        ),
        ("<a HREF\n=\n//a>A</a>", "<a HR_F\n=\n//a>A</a>"),
        ("<a href='&#47;/a'>A</a>", "<a hr_f='&#47;/a'>A</a>"),
        ("<a href=", "<a hr_f="),
        (
            "<a><set attributeName='&#104;ref' to='//a'/></a>",
            "<a><set attribute_ame='&#104;ref' to='//a'/></a>",
        ),
        (
            "<a href=\"#hours\">Hours</a>",
            "<a href=\"#hours\">Hours</a>",
        ),
        ("<a href = #hours>Hours</a>", "<a href = #hours>Hours</a>"),
        (
            "<image href='DATA:image/png;base64,eA=='/>",
            "<image href='DATA:image/png;base64,eA=='/>",
        ),
        ("An href of ours, and href", "An href of ours, and href"),
    ] {
        let page = tamed(html.as_bytes().to_vec());
        assert_eq!(String::from_utf8(page).unwrap(), tamed_html);
    }
}

#[tokio::test]
async fn the_line_is_there_only_for_a_page_that_needs_scripts() {
    for (n, (html, needs)) in [
        ("<h1>Menu</h1><p>Come on = go, one=1</p>", false),
        ("<a href='#hours'>Hours</a>", false),
        ("<SCRIPT>go()</SCRIPT>", true),
        ("<a href='JavaScript:go()'>Go</a>", true),
        ("<body\nonload=go()>", true),
        ("<img src=''onerror=go()>", true),
    ]
    .into_iter()
    .enumerate()
    {
        let (_, row) = made(&format!("alone-line-{n}"), "Menu.html", html.as_bytes());
        let link = link(&row).await;
        let frame = get_as(FIREFOX, &link, &[]).await;
        let says = |frame: &Answer| frame.text().contains("may not work here");
        assert_eq!(says(&frame), needs, "{html}");
        let same = [("cookie", frame.cookie())];
        let same = same.each_ref().map(|(name, value)| (*name, value.as_str()));
        assert!(!says(&get(&link, &same).await), "{html}");
    }
}

/// `+` can be a `<` in other letters, so nothing can be taken out of them.
#[tokio::test]
async fn a_page_in_other_letters_is_shown_only_where_it_may_run() {
    let (_, row) = made("alone-letters", "Menu.html", b"<h1>Gr\xf6\xdfe</h1>");
    let link = link(&row).await;
    let page = format!("{link}{}", get(&link, &[]).await.framed());
    let shown = get(&page, &[]).await;
    assert_eq!(
        (shown.status, shown.header("content-type")),
        (StatusCode::OK, "text/html")
    );
    let not_shown = get_as(FIREFOX, &page, &[]).await;
    assert_eq!(not_shown.status, StatusCode::UNSUPPORTED_MEDIA_TYPE);
    assert!(not_shown.text().contains("Save a copy"));
}

#[test]
fn only_a_browser_that_holds_back_calls_may_run_a_page() {
    for (agent, holds) in [
        (CHROME, true),
        (
            "Mozilla/5.0 (Windows NT 10.0) Chrome/159.0.0.0 Safari/537.36 Edg/159.0.0.0",
            true,
        ),
        (
            "Mozilla/5.0 (Linux; Android 10; K) Chrome/152.0.0.0 Mobile Safari/537.36",
            true,
        ),
        (
            "Mozilla/5.0 (X11; Linux x86_64) Chrome/151.0.0.0 Safari/537.36",
            false,
        ),
        (
            "Mozilla/5.0 (Windows NT 10.0) Chrome/64.0.3282.140 Safari/537.36 Edge/18.17763",
            false,
        ),
        (
            "Mozilla/5.0 (Linux; Android 10; K; wv) Version/4.0 Chrome/159.0.0.0 Mobile Safari/537.36",
            false,
        ),
        (FIREFOX, false),
        (
            "Mozilla/5.0 (Macintosh) AppleWebKit/605.1.15 Version/26.0 Safari/605.1.15",
            false,
        ),
        (
            "Mozilla/5.0 (iPhone) AppleWebKit/605.1.15 CriOS/159.0.0.0 Mobile/15E148 Safari/604.1",
            false,
        ),
        ("Mozilla/5.0 HeadlessChrome/159.0.0.0 Safari/537.36", false),
        ("Chrome/", false),
        ("Chrome/x152", false),
        ("", false),
    ] {
        let mut headers = HeaderMap::new();
        headers.insert(header::USER_AGENT, HeaderValue::from_str(agent).unwrap());
        assert_eq!(holds_calls(&headers), holds, "{agent}");
    }
    assert!(!holds_calls(&HeaderMap::new()));
}

/// `location = ...`, a refresh, a link and a redirect would lead the frame away.
/// Only the address of the page itself may stand in it.
#[tokio::test]
async fn a_page_cannot_lead_its_tab_elsewhere() {
    let (_, row) = made("alone-leads", "Menu.html", PAGE.as_bytes());
    let link = link(&row).await;
    let frame = get(&link, &[]).await;
    let place = format!("{HOST}{link}{}", frame.framed());
    assert_eq!(frame.policy("frame-src"), [place.as_str()]);
    assert_eq!(frame.policy("default-src"), ["'none'"]);
    assert_eq!(frame.policy("script-src"), Vec::<&str>::new());
    assert_eq!(frame.policy("frame-ancestors"), ["'none'"]);
    assert!(frame.text().contains("<iframe sandbox=\"allow-scripts\" "));
    assert!(!frame.text().contains("<script"));
}

#[tokio::test]
async fn whoever_opened_the_tab_is_out_of_reach() {
    let (_, row) = made("alone-opener", "Menu.html", PAGE.as_bytes());
    let frame = get(&link(&row).await, &[]).await;
    assert_eq!(frame.header("cross-origin-opener-policy"), "same-origin");
    let cookie = frame.header("set-cookie");
    assert!(cookie.contains("; HttpOnly") && cookie.contains("; Path=/preview/alone/"));
}

#[tokio::test]
async fn nothing_beside_the_page_is_there() {
    let (path, row) = made("alone-beside", "Menu.html", PAGE.as_bytes());
    std::fs::write(path.with_file_name("Private.html"), "private").unwrap();
    let link = link(&row).await;
    let frame = get(&link, &[]).await;
    let cookie = frame.cookie();
    for beside in [
        "Private.html",
        "Menu.html",
        "..%2FPrivate.html",
        "../Private.html",
        "a/Private.html",
    ] {
        let answer = get(&format!("{link}{beside}"), &[("cookie", &cookie)]).await;
        assert_eq!(answer.status, StatusCode::NOT_FOUND, "{beside}");
        assert!(!answer.text().contains("private"), "{beside}");
    }
}

#[tokio::test]
async fn a_second_browser_with_the_same_link_is_refused() {
    let (_, row) = made("alone-second", "Menu.html", PAGE.as_bytes());
    let link = link(&row).await;
    // What looks at a link before a person does takes nothing.
    let head = ask(Request::head(&link), Body::empty(), None).await;
    assert_eq!(head.status, StatusCode::METHOD_NOT_ALLOWED);

    let first = get(&link, &[]).await;
    assert_eq!(first.status, StatusCode::OK);
    for cookie in ["", "troupe-page=0123456789abcdef0123456789abcdef"] {
        let second = get(&link, &[("cookie", cookie)]).await;
        assert_eq!(second.status, StatusCode::FORBIDDEN);
        assert!(second.text().contains("opened in another browser"));
        assert!(!second.text().contains(&first.framed()));
        assert_eq!(second.header("set-cookie"), "");
    }
    // The other cookies of this address do not get in its way.
    let mixed = format!("troupe_ui=rune; {}; a=b", first.cookie());
    let again = get(&link, &[("cookie", &mixed)]).await;
    assert_eq!(again.status, StatusCode::OK);
}

#[tokio::test]
async fn the_page_stands_in_its_frame_only() {
    let (_, row) = made("alone-framed", "Menu.html", PAGE.as_bytes());
    let link = link(&row).await;
    let frame = get(&link, &[]).await;
    let page = format!("{link}{}", frame.framed());
    for (loaded_for, status) in [
        ("iframe", StatusCode::OK),
        ("document", StatusCode::FORBIDDEN),
        ("serviceworker", StatusCode::FORBIDDEN),
        ("empty", StatusCode::FORBIDDEN),
    ] {
        let answer = get(&page, &[("sec-fetch-dest", loaded_for)]).await;
        assert_eq!(answer.status, status, "{loaded_for}");
    }
}

#[tokio::test]
async fn a_page_that_changed_or_went_is_not_shown() {
    let (path, row) = made("alone-changed", "Menu.html", PAGE.as_bytes());
    let link = link(&row).await;
    let page = format!("{link}{}", get(&link, &[]).await.framed());
    std::fs::write(&path, "<h1>Another menu</h1>").unwrap();
    let changed = get(&page, &[]).await;
    assert_eq!(changed.status, StatusCode::CONFLICT);
    assert!(changed.text().contains("This page has changed since."));
    assert_eq!(changed.policy("sandbox"), Vec::<&str>::new());
    assert_eq!(changed.policy("default-src"), ["'none'"]);
    assert_eq!(wants(&row, HOST).await["code"], "CREW_FILE_CHANGED");

    std::fs::remove_file(&path).unwrap();
    assert_eq!(get(&page, &[]).await.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn only_a_web_page_of_at_most_ten_megabytes_gets_a_link() {
    let mut large = PAGE.as_bytes().to_vec();
    large.resize(MAX_PAGE_BYTES as usize, b' ');
    let (_, fits) = made("alone-fits", "Menu.html", &large);
    assert_eq!(wants(&fits, HOST).await["success"], true);
    large.push(b' ');
    for (id, name, bytes, code) in [
        ("alone-large", "Menu.html", &large[..], "FILE_TOO_LARGE"),
        (
            "alone-script",
            "Menu.txt",
            &b"<script>"[..],
            "UNSUPPORTED_MEDIA",
        ),
        (
            "alone-false",
            "Menu.html",
            &b"%PDF-1.7 ten"[..],
            "UNSUPPORTED_MEDIA",
        ),
        (
            "alone-drawing",
            "Menu.svg",
            &b"<svg/>"[..],
            "UNSUPPORTED_MEDIA",
        ),
    ] {
        let (_, row) = made(id, name, bytes);
        let answer = wants(&row, HOST).await;
        assert_eq!(answer["code"], code, "{name}");
        assert!(answer.get("data").is_none(), "{name}");
    }
}

#[tokio::test]
async fn nobody_gets_a_link_without_signing_in() {
    let (_, row) = made("alone-signed", "Menu.html", PAGE.as_bytes());
    let asked = json!({ "id": row.id, "mark": row.mark, "origin": HOST });
    let request = Request::post("/html-preview/alone").header("content-type", "application/json");
    let answer = ask(request, Body::from(asked.to_string()), Some("secret")).await;
    assert_eq!(answer.status, StatusCode::UNAUTHORIZED);
}

/// The frame could not keep the page from leading it into the app.
#[tokio::test]
async fn a_page_gets_no_link_where_its_frame_cannot_be_named() {
    let (_, row) = made("alone-unnamed", "Menu.html", PAGE.as_bytes());
    for origin in ["http://[::1]:8080", ""] {
        let answer = wants(&row, origin).await;
        assert_eq!(answer["code"], "UNSUPPORTED_MEDIA", "{origin}");
        assert!(answer.get("data").is_none(), "{origin}");
    }
}

/// The name is the AI's, too.
#[cfg(unix)]
#[tokio::test]
async fn a_name_writes_nothing_into_the_frame() {
    let name = "a&b\u{202e}\"><img src=x onerror=1>.html";
    let (_, row) = made("alone-name", name, PAGE.as_bytes());
    let frame = get(&link(&row).await, &[]).await;
    let shown = "a&amp;b___img src=x onerror=1_.html";
    assert_eq!(row.name, "a&b___img src=x onerror=1_.html");
    assert!(frame.text().contains(&format!("<title>{shown}</title>")));
    assert!(!frame.text().contains("<img"));
}

fn page(until: Instant) -> Page {
    Page {
        id: "row".into(),
        item: None,
        mark: "mark".into(),
        name: "Menu.html".into(),
        origin: HOST.into(),
        claim: None,
        until,
    }
}

#[test]
fn a_link_ends_by_itself_and_with_the_access() {
    let pages = Pages::default();
    let start = Instant::now();
    pages.add("a".into(), page(start + LIVES), start);
    let opened = start + LIVES / 2;
    let (_, claim) = pages.enter("a", None, opened).ok().unwrap();
    // The browser that has it can load it for as long again.
    let late = opened + LIVES - Duration::from_secs(1);
    assert!(pages.enter("a", Some(&claim), late).is_ok());
    assert!(pages.framed("a", &claim, late).is_some());
    let over = opened + LIVES;
    assert_eq!(pages.enter("a", Some(&claim), over).err(), Some(Shut::Over));
    assert!(pages.framed("a", &claim, over).is_none());

    pages.add("b".into(), page(start + LIVES), start);
    assert_eq!(pages.enter("b", None, over).err(), Some(Shut::Over));
    assert!(pages.close_all() >= 1);
    assert_eq!(pages.enter("b", None, start).err(), Some(Shut::Over));
}

#[test]
fn a_policy_gets_an_address_and_nothing_else() {
    for (origin, named) in [
        ("https://troupe.example", Some("https://troupe.example")),
        ("http://192.168.1.4:8080/", Some("http://192.168.1.4:8080")),
        (
            "https://troupe.example:443/a?b",
            Some("https://troupe.example"),
        ),
        // It has no form in a policy.
        ("http://[::1]:8080", None),
        ("https://a; script-src *", None),
        ("https://a;b.example", None),
        ("javascript:alert(1)", None),
        ("", None),
    ] {
        assert_eq!(nameable(origin).as_deref(), named, "{origin}");
    }
}
