use std::borrow::Cow;
use std::path::{Path, PathBuf};

use axum::body::{to_bytes, Body};
use axum::http::{header, Method, Request, StatusCode};
use axum::Router;
use tower::ServiceExt as _;

use super::{layer, layer_with, resolve_with, BundleFile, RuneClient, Source};
use crate::web::assets::static_service_from;

const REACT_INDEX: &str = "<!doctype html><title>react</title>";
const RUNE_INDEX: &str = "<!doctype html><title>rune</title>";
const EMBEDDED_INDEX: &str = "<!doctype html><title>embedded rune</title>";
const WASM: &[u8] = b"\0asm\x01\0\0\0";

/// A served root laid out like a real host: the React bundle, the Rune bundle
/// beside it, and a secret one level above the Rune bundle.
struct Fixture {
    // Held for the tempdir's lifetime everywhere; read only by the unix symlink tests.
    #[cfg_attr(not(unix), allow(dead_code))]
    root: tempfile::TempDir,
    react: PathBuf,
    rune: PathBuf,
}

fn fixture() -> Fixture {
    let root = tempfile::tempdir().expect("tempdir");
    let react = root.path().join("react");
    let rune = root.path().join("rune");
    std::fs::create_dir_all(&react).expect("react dir");
    std::fs::create_dir_all(rune.join("fonts")).expect("rune dir");
    std::fs::write(react.join("index.html"), REACT_INDEX).expect("react index");
    std::fs::write(rune.join("index.html"), RUNE_INDEX).expect("rune index");
    std::fs::write(rune.join("app.js"), "export default 1").expect("rune js");
    std::fs::write(rune.join("app_bg.wasm"), WASM).expect("rune wasm");
    std::fs::write(rune.join("fonts/inter.woff2"), b"wOF2").expect("rune font");
    std::fs::write(rune.join("fonts/my font.woff2"), b"spaced").expect("spaced font");
    std::fs::write(root.path().join("secret.txt"), "top secret").expect("secret");
    Fixture { root, react, rune }
}

fn react_router(react: &Path) -> Router {
    Router::new().fallback_service(static_service_from(react))
}

fn app(react: &Path, rune: Option<&Path>) -> Router {
    let client = rune.map_or(RuneClient::Off, |dir| RuneClient::Dir(dir.to_path_buf()));
    layer(react_router(react), client)
}

/// A stand-in for the bundle a `rune-web` build embeds.
fn fake_embedded(path: &str) -> Option<BundleFile> {
    let data: &'static [u8] = match path {
        "index.html" => EMBEDDED_INDEX.as_bytes(),
        "app_bg.wasm" => WASM,
        "fonts/my font.woff2" => b"spaced",
        _ => return None,
    };
    Some(BundleFile {
        mime: crate::web::assets::bundle_mime(path),
        opaque: "fake".into(),
        data: Cow::Borrowed(data),
    })
}

fn embedded_app(react: &Path) -> Router {
    layer_with(react_router(react), Some(Source::Embedded(fake_embedded)))
}

struct Reply {
    status: StatusCode,
    content_type: Option<String>,
    location: Option<String>,
    set_cookie: Option<String>,
    cache_control: Option<String>,
    body: Vec<u8>,
}

async fn send(app: Router, request: Request<Body>) -> Reply {
    let response = app.oneshot(request).await.expect("response");
    let header_value = |name: header::HeaderName| {
        response
            .headers()
            .get(name)
            .map(|value| value.to_str().expect("ascii").to_string())
    };
    let content_type = header_value(header::CONTENT_TYPE);
    let location = header_value(header::LOCATION);
    let set_cookie = header_value(header::SET_COOKIE);
    let cache_control = header_value(header::CACHE_CONTROL);
    let status = response.status();
    let body = to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("body")
        .to_vec();
    Reply {
        status,
        content_type,
        location,
        set_cookie,
        cache_control,
        body,
    }
}

async fn get(app: Router, uri: &str) -> Reply {
    send(app, Request::get(uri).body(Body::empty()).expect("request")).await
}

async fn get_with_cookie(app: Router, uri: &str, cookie: &str) -> Reply {
    let request = Request::get(uri)
        .header(header::COOKIE, cookie)
        .body(Body::empty())
        .expect("request");
    send(app, request).await
}

fn assert_redirects_to_mount(reply: &Reply, what: &str) {
    assert_redirects_to(reply, "/rune/", what);
}

fn assert_redirects_to(reply: &Reply, location: &str, what: &str) {
    assert_eq!(reply.status, StatusCode::TEMPORARY_REDIRECT, "{what}");
    assert_eq!(reply.location.as_deref(), Some(location), "{what}");
    assert_eq!(reply.cache_control.as_deref(), Some("no-store"), "{what}");
}

fn assert_react(reply: &Reply, what: &str) {
    assert_eq!(reply.status, StatusCode::OK, "{what}");
    assert_eq!(reply.body, REACT_INDEX.as_bytes(), "{what}");
}

// --- serving the bundle ---

#[tokio::test]
async fn serves_the_wasm_as_application_wasm_when_on() {
    let f = fixture();
    let reply = get(app(&f.react, Some(&f.rune)), "/rune/app_bg.wasm").await;
    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(reply.content_type.as_deref(), Some("application/wasm"));
    assert_eq!(reply.body, WASM);
}

#[tokio::test]
async fn serves_the_bundle_files_when_on() {
    let f = fixture();
    let cases = [
        ("/rune/", "text/html; charset=utf-8", RUNE_INDEX.as_bytes()),
        (
            "/rune/index.html",
            "text/html; charset=utf-8",
            RUNE_INDEX.as_bytes(),
        ),
        (
            "/rune/app.js",
            "text/javascript; charset=utf-8",
            b"export default 1".as_slice(),
        ),
        ("/rune/fonts/inter.woff2", "font/woff2", b"wOF2".as_slice()),
    ];
    for (uri, content_type, body) in cases {
        let reply = get(app(&f.react, Some(&f.rune)), uri).await;
        assert_eq!(reply.status, StatusCode::OK, "{uri}");
        assert_eq!(reply.content_type.as_deref(), Some(content_type), "{uri}");
        assert_eq!(reply.body, body, "{uri}");
    }
}

#[tokio::test]
async fn serves_percent_encoded_names() {
    let f = fixture();
    for (uri, body) in [
        ("/rune/fonts/my%20font.woff2", b"spaced".as_slice()),
        ("/rune/app%2Ejs", b"export default 1".as_slice()),
        ("/rune/%61pp.js", b"export default 1".as_slice()),
    ] {
        let reply = get(app(&f.react, Some(&f.rune)), uri).await;
        assert_eq!(reply.status, StatusCode::OK, "{uri}");
        assert_eq!(reply.body, body, "{uri}");
    }
}

#[tokio::test]
async fn bare_mount_redirects_to_the_slash_form_when_on() {
    let f = fixture();
    let reply = get(app(&f.react, Some(&f.rune)), "/rune").await;
    assert_redirects_to_mount(&reply, "/rune");
}

#[tokio::test]
async fn every_rune_path_is_404_when_off() {
    let f = fixture();
    for uri in [
        "/rune",
        "/rune/",
        "/rune/index.html",
        "/rune/app_bg.wasm",
        "/rune/route",
    ] {
        let reply = get(app(&f.react, None), uri).await;
        assert_eq!(reply.status, StatusCode::NOT_FOUND, "{uri}");
        assert_eq!(reply.body, b"404 Not Found", "{uri}");
    }
}

#[tokio::test]
async fn a_missing_bundle_file_is_404_not_the_react_shell() {
    let f = fixture();
    let reply = get(app(&f.react, Some(&f.rune)), "/rune/missing.js").await;
    assert_eq!(reply.status, StatusCode::NOT_FOUND);
    assert_eq!(reply.body, b"404 Not Found");
}

#[tokio::test]
async fn a_directory_inside_the_bundle_is_404() {
    let f = fixture();
    let reply = get(app(&f.react, Some(&f.rune)), "/rune/fonts").await;
    assert_eq!(reply.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn refuses_paths_that_leave_the_bundle_dir() {
    let f = fixture();
    for uri in [
        "/rune/../secret.txt",
        "/rune/fonts/../../secret.txt",
        "/rune/./app.js",
        "/rune//app.js",
        "/rune/..%2fsecret.txt",
        "/rune/%2e%2e/secret.txt",
        "/rune/%2e%2e/",
        "/rune/%2E%2E%2Fsecret.txt",
        "/rune/fonts%2f..%2f..%2fsecret.txt",
        "/rune/..%5csecret.txt",
        "/rune/C:/secret.txt",
        "/rune/C%3a/secret.txt",
        "/rune/app.js%00",
        "/rune/%ff.js",
    ] {
        let reply = get(app(&f.react, Some(&f.rune)), uri).await;
        assert_eq!(reply.status, StatusCode::NOT_FOUND, "{uri}");
        assert_eq!(reply.body, b"404 Not Found", "{uri}");
    }
}

#[cfg(unix)]
#[tokio::test]
async fn refuses_symlinks_inside_the_bundle_dir() {
    let f = fixture();
    std::os::unix::fs::symlink(f.root.path().join("secret.txt"), f.rune.join("link.txt"))
        .expect("file link");
    std::os::unix::fs::symlink(f.root.path(), f.rune.join("up")).expect("dir link");
    std::os::unix::fs::symlink(f.rune.join("app.js"), f.rune.join("inner.js")).expect("inner link");
    for uri in ["/rune/link.txt", "/rune/up/secret.txt", "/rune/inner.js"] {
        let reply = get(app(&f.react, Some(&f.rune)), uri).await;
        assert_eq!(reply.status, StatusCode::NOT_FOUND, "{uri}");
        assert_eq!(reply.body, b"404 Not Found", "{uri}");
    }
}

#[cfg(unix)]
#[tokio::test]
async fn a_symlinked_bundle_root_is_served() {
    let f = fixture();
    let link = f.root.path().join("current");
    std::os::unix::fs::symlink(&f.rune, &link).expect("root link");
    let reply = get(app(&f.react, Some(&link)), "/rune/app.js").await;
    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(reply.body, b"export default 1");
}

#[tokio::test]
async fn refuses_methods_other_than_get_and_head() {
    let f = fixture();
    let request = Request::builder()
        .method(Method::POST)
        .uri("/rune/app.js")
        .body(Body::empty())
        .expect("request");
    let reply = send(app(&f.react, Some(&f.rune)), request).await;
    assert_eq!(reply.status, StatusCode::METHOD_NOT_ALLOWED);
}

// --- the embedded bundle and the off switch ---

#[tokio::test]
async fn serves_the_embedded_bundle_without_a_dir() {
    let f = fixture();
    let reply = get(embedded_app(&f.react), "/rune/").await;
    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(reply.body, EMBEDDED_INDEX.as_bytes());
    let reply = get(embedded_app(&f.react), "/rune/fonts/my%20font.woff2").await;
    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(reply.body, b"spaced");
    let reply = get(embedded_app(&f.react), "/rune/%2e%2e/secret.txt").await;
    assert_eq!(reply.status, StatusCode::NOT_FOUND);
    let reply = get(embedded_app(&f.react), "/?ui=rune").await;
    assert_redirects_to_mount(&reply, "embedded ?ui=rune");
}

#[test]
fn the_dir_wins_over_the_embedded_bundle() {
    let dir = PathBuf::from("/srv/rune");
    assert_eq!(
        resolve_with(false, Some(dir.clone()), true),
        RuneClient::Dir(dir.clone())
    );
    assert_eq!(
        resolve_with(false, Some(dir.clone()), false),
        RuneClient::Dir(dir)
    );
}

#[test]
fn the_embedded_bundle_is_used_without_a_dir() {
    assert_eq!(resolve_with(false, None, true), RuneClient::Embedded);
    assert_eq!(resolve_with(false, None, false), RuneClient::Off);
}

#[test]
fn the_off_switch_wins_over_every_bundle() {
    assert_eq!(resolve_with(true, None, true), RuneClient::Off);
    assert_eq!(
        resolve_with(true, Some(PathBuf::from("/srv/rune")), true),
        RuneClient::Off
    );
}

#[tokio::test]
async fn off_switch_serves_404_and_react_everywhere() {
    let f = fixture();
    let off = resolve_with(true, Some(f.rune.clone()), true);
    let off_app = || layer(react_router(&f.react), off.clone());
    let reply = get(off_app(), "/rune/").await;
    assert_eq!(reply.status, StatusCode::NOT_FOUND);
    // Off means React is the only client, whatever the cookie says.
    for cookie in [None, Some("troupe_ui=rune"), Some("troupe_ui=react")] {
        let reply = match cookie {
            Some(cookie) => get_with_cookie(off_app(), "/", cookie).await,
            None => get(off_app(), "/").await,
        };
        assert_react(&reply, cookie.unwrap_or("no cookie"));
        assert_eq!(reply.set_cookie, None, "{cookie:?}");
    }
    let reply = get(off_app(), "/?ui=rune").await;
    assert_react(&reply, "?ui=rune with the client off");
    assert_eq!(reply.set_cookie, None);
    // The explicit React choice is still remembered, so it holds if the
    // client comes back.
    let reply = get(off_app(), "/?ui=react").await;
    assert_react(&reply, "?ui=react with the client off");
    assert!(reply.set_cookie.is_some());
}

/// Without the `rune-web` feature nothing is embedded: a server with no
/// bundle directory answers `/rune/` with 404 and `?ui=rune` with React.
#[cfg(not(feature = "rune-web"))]
#[tokio::test]
async fn without_the_feature_rune_is_404_and_ui_rune_serves_react() {
    assert!(!super::embedded_bundle_ready());
    let client = RuneClient::resolve(false, None);
    assert_eq!(client, RuneClient::Off);
    let f = fixture();
    let reply = get(layer(react_router(&f.react), client.clone()), "/rune/").await;
    assert_eq!(reply.status, StatusCode::NOT_FOUND);
    let reply = get(layer(react_router(&f.react), client.clone()), "/").await;
    assert_react(&reply, "no cookie without the feature");
    let reply = get(layer(react_router(&f.react), client.clone()), "/?ui=rune").await;
    assert_react(&reply, "?ui=rune without the feature");
    let reply = get_with_cookie(layer(react_router(&f.react), client), "/", "troupe_ui=rune").await;
    assert_react(&reply, "cookie without the feature");
}

/// With the feature and a built bundle, a server with no directory serves
/// the embedded copy.
#[cfg(feature = "rune-web")]
#[tokio::test]
async fn with_the_feature_the_embedded_bundle_is_served_without_a_dir() {
    if !super::embedded_bundle_ready() {
        eprintln!("skipped: apps/rune/target/web-troupe/index.html is not built");
        return;
    }
    let client = RuneClient::resolve(false, None);
    assert_eq!(client, RuneClient::Embedded);
    let f = fixture();
    let reply = get(layer(react_router(&f.react), client.clone()), "/rune/").await;
    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(
        reply.content_type.as_deref(),
        Some("text/html; charset=utf-8")
    );
    let reply = get(layer(react_router(&f.react), client), "/?ui=rune").await;
    assert_redirects_to_mount(&reply, "embedded ?ui=rune");
    assert_eq!(RuneClient::resolve(true, None), RuneClient::Off);
}

// --- the per-device choice ---

#[tokio::test]
async fn ui_rune_sets_the_cookie_and_redirects_to_the_mount() {
    let f = fixture();
    for (uri, location) in [
        ("/?ui=rune", "/rune/"),
        ("/?ui=rune&debug=1", "/rune/?debug=1"),
        ("/?debug=1&ui=rune", "/rune/?debug=1"),
    ] {
        let reply = get(app(&f.react, Some(&f.rune)), uri).await;
        assert_redirects_to(&reply, location, uri);
        let cookie = reply.set_cookie.expect("Set-Cookie");
        assert!(cookie.starts_with("troupe_ui=rune;"), "{cookie}");
        assert!(cookie.contains("Max-Age=31536000"), "{cookie}");
        assert!(cookie.contains("SameSite=Lax"), "{cookie}");
        assert!(cookie.contains("Path=/"), "{cookie}");
    }
}

#[tokio::test]
async fn the_rune_cookie_redirects_to_the_mount() {
    let f = fixture();
    for cookie in [
        "troupe_ui=rune",
        "a=b; troupe_ui=rune",
        "troupe_ui=rune;theme=dark",
    ] {
        let reply = get_with_cookie(app(&f.react, Some(&f.rune)), "/", cookie).await;
        assert_redirects_to_mount(&reply, cookie);
        assert_eq!(reply.set_cookie, None, "{cookie}");
    }
    let head = Request::head("/")
        .header(header::COOKIE, "troupe_ui=rune")
        .body(Body::empty())
        .expect("request");
    let reply = send(app(&f.react, Some(&f.rune)), head).await;
    assert_redirects_to_mount(&reply, "HEAD /");
}

#[tokio::test]
async fn root_without_the_cookie_hands_off_to_rune() {
    let f = fixture();
    // Rune is the default: only a cookie that explicitly names React keeps
    // this device on the classic client.
    // The handoff keeps every pair except the `ui=`/`fallback=` markers.
    for (uri, location) in [
        ("/", "/rune/"),
        ("/?debug=1", "/rune/?debug=1"),
        ("/?ui=", "/rune/"),
        ("/?ui=runes", "/rune/"),
        ("/?ui=RUNE", "/rune/"),
        ("/?xui=rune", "/rune/?xui=rune"),
        ("/?fallback=1", "/rune/"),
    ] {
        let reply = get(app(&f.react, Some(&f.rune)), uri).await;
        assert_redirects_to(&reply, location, uri);
        assert_eq!(reply.set_cookie, None, "{uri}");
    }
    let head = Request::head("/").body(Body::empty()).expect("request");
    let reply = send(app(&f.react, Some(&f.rune)), head).await;
    assert_redirects_to_mount(&reply, "HEAD /");
}

#[tokio::test]
async fn the_react_cookie_serves_react() {
    let f = fixture();
    for cookie in [
        "troupe_ui=react",
        "a=b; troupe_ui=react",
        "troupe_ui=react;theme=dark",
    ] {
        let reply = get_with_cookie(app(&f.react, Some(&f.rune)), "/", cookie).await;
        assert_react(&reply, cookie);
        assert_eq!(reply.set_cookie, None, "{cookie}");
    }
}

#[tokio::test]
async fn ui_react_sets_the_cookie_for_a_year_and_serves_react() {
    let f = fixture();
    for uri in ["/?ui=react", "/?ui=react&debug=1", "/?debug=1&ui=react"] {
        let reply = get_with_cookie(app(&f.react, Some(&f.rune)), uri, "troupe_ui=rune").await;
        assert_react(&reply, uri);
        let cookie = reply.set_cookie.expect("Set-Cookie");
        assert!(cookie.starts_with("troupe_ui=react;"), "{cookie}");
        assert!(cookie.contains("Max-Age=31536000"), "{cookie}");
        assert!(cookie.contains("SameSite=Lax"), "{cookie}");
        assert!(cookie.contains("Path=/"), "{cookie}");
    }
}

#[tokio::test]
async fn ui_react_fallback_sets_a_session_cookie_and_serves_react() {
    let f = fixture();
    for uri in ["/?ui=react&fallback=1", "/?fallback=1&ui=react"] {
        let reply = get_with_cookie(app(&f.react, Some(&f.rune)), uri, "troupe_ui=rune").await;
        assert_react(&reply, uri);
        let cookie = reply.set_cookie.expect("Set-Cookie");
        assert!(cookie.starts_with("troupe_ui=react;"), "{cookie}");
        // A session cookie carries neither Max-Age nor Expires.
        assert!(!cookie.contains("Max-Age"), "{cookie}");
        assert!(!cookie.contains("Expires"), "{cookie}");
        assert!(cookie.contains("SameSite=Lax"), "{cookie}");
        assert!(cookie.contains("Path=/"), "{cookie}");
    }
    // Only `fallback=1` is the boot-failure marker; any other value keeps the
    // year-long opt-out.
    for uri in ["/?ui=react&fallback=0", "/?ui=react&fallback"] {
        let reply = get(app(&f.react, Some(&f.rune)), uri).await;
        assert_react(&reply, uri);
        let cookie = reply.set_cookie.expect("Set-Cookie");
        assert!(cookie.contains("Max-Age=31536000"), "{cookie}");
    }
}

#[tokio::test]
async fn a_bundle_without_index_html_keeps_the_root_on_react() {
    let f = fixture();
    let dir = f.root.path().join("rune-no-index");
    std::fs::create_dir_all(&dir).expect("rune dir");
    std::fs::write(dir.join("app.js"), "export default 1").expect("rune js");
    let broken = || layer(react_router(&f.react), RuneClient::Dir(dir.clone()));
    // A typo'd, empty or half-written bundle directory must not send every
    // cookieless device to a 404.
    for uri in ["/", "/?host=h1&chat=c1"] {
        let reply = get(broken(), uri).await;
        assert_react(&reply, uri);
        assert_eq!(reply.set_cookie, None, "{uri}");
    }
    // The explicit switch still goes where it was asked to go.
    let reply = get(broken(), "/?ui=rune").await;
    assert_redirects_to_mount(&reply, "explicit ?ui=rune");
    // The bundle's own files still serve.
    let reply = get(broken(), "/rune/app.js").await;
    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(reply.body, b"export default 1");
    // An `index.html` that is not a file is no page to hand off to either.
    std::fs::create_dir_all(dir.join("index.html")).expect("index.html dir");
    let reply = get(broken(), "/").await;
    assert_react(&reply, "index.html is a directory");
}

#[tokio::test]
async fn the_handoff_keeps_the_other_query_pairs() {
    let f = fixture();
    for (uri, location) in [
        ("/?host=h1&chat=c1", "/rune/?host=h1&chat=c1"),
        ("/?ui=rune&host=h1&chat=c1", "/rune/?host=h1&chat=c1"),
        ("/?host=h1&ui=rune&chat=c1", "/rune/?host=h1&chat=c1"),
        ("/?host=h1&chat=c1&ui=rune", "/rune/?host=h1&chat=c1"),
        ("/?host=h1&ui=rune", "/rune/?host=h1"),
        ("/?ui=rune&fallback=1&host=h1", "/rune/?host=h1"),
        ("/?ui=rune", "/rune/"),
        ("/?fallback=1", "/rune/"),
        ("/rune?host=h1&chat=c1", "/rune/?host=h1&chat=c1"),
    ] {
        let reply = get(app(&f.react, Some(&f.rune)), uri).await;
        assert_eq!(reply.status, StatusCode::TEMPORARY_REDIRECT, "{uri}");
        assert_eq!(reply.location.as_deref(), Some(location), "{uri}");
        assert_eq!(reply.cache_control.as_deref(), Some("no-store"), "{uri}");
    }
}

#[tokio::test]
async fn the_cookie_only_steers_the_root() {
    let f = fixture();
    for uri in ["/index.html", "/projects/rune", "/assets/missing.js"] {
        let reply = get_with_cookie(app(&f.react, Some(&f.rune)), uri, "troupe_ui=rune").await;
        assert_ne!(reply.status, StatusCode::TEMPORARY_REDIRECT, "{uri}");
    }
}

#[tokio::test]
async fn other_paths_stay_on_react_when_on() {
    let f = fixture();
    for uri in [
        "/index.html",
        "/runes",
        "/projects/rune",
        "/assets/missing.js",
    ] {
        let reply = get(app(&f.react, Some(&f.rune)), uri).await;
        assert_react(&reply, uri);
    }
}
