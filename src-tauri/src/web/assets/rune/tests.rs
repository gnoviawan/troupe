use std::borrow::Cow;
use std::path::{Path, PathBuf};

use axum::body::{to_bytes, Body};
use axum::http::{header, HeaderMap, Method, Request, StatusCode};
use axum::Router;
use tower::ServiceExt as _;

use super::{
    accepted_encodings, layer, layer_with, resolve_with, BundleFile, Encoding, RuneClient, Source,
};
use crate::web::assets::{static_compression_layer, static_service_from};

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
        "app_bg.wasm.br" => b"embedded br",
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
    headers: HeaderMap,
    body: Vec<u8>,
}

impl Reply {
    fn header(&self, name: header::HeaderName) -> Option<&str> {
        self.headers
            .get(name)
            .map(|value| value.to_str().expect("ascii"))
    }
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
    let headers = response.headers().clone();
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
        headers,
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

// --- encodings and validators ---

const WASM_ETAG: &str = "W/\"93a44bbb96c751218e4c00d479e4c14358122a389acca16205b1e4d0dc5f9476\"";
/// Of the wasm with the two copies of [`precompressed`] beside it.
const WASM_COPIES_ETAG: &str = "W/\"22ffbad393026c1fe983dc75dd07691387aac92676fe142f49d6b0d6287995dc\"";
const APP_JS_ETAG: &str = "W/\"f2ed650f15f224fa0836d26fabb81f0e219e1e3515d41640040073b222ffcbfd\"";
const APP_JS_2_ETAG: &str =
    "W/\"4cdd0811057b29ff58f03a0e805c72460db24973c1289cf991dee2e1467df743\"";

/// Writes the wasm's `br` and `gzip` copies. They are big enough that the
/// compression layer would compress them again if it were allowed to.
fn precompressed(f: &Fixture) -> (Vec<u8>, Vec<u8>) {
    let br = vec![b'b'; 1000];
    let gz = vec![b'g'; 1000];
    std::fs::write(f.rune.join("app_bg.wasm.br"), &br).expect("br copy");
    std::fs::write(f.rune.join("app_bg.wasm.gz"), &gz).expect("gz copy");
    (br, gz)
}

async fn get_encoded(app: Router, uri: &str, accept: &str) -> Reply {
    let request = Request::get(uri)
        .header(header::ACCEPT_ENCODING, accept)
        .body(Body::empty())
        .expect("request");
    send(app, request).await
}

#[tokio::test]
async fn sends_the_br_copy_to_a_browser() {
    let f = fixture();
    let (br, _) = precompressed(&f);
    let reply = get_encoded(
        app(&f.react, Some(&f.rune)),
        "/rune/app_bg.wasm",
        "gzip, deflate, br, zstd",
    )
    .await;
    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(reply.body, br);
    assert_eq!(reply.header(header::CONTENT_ENCODING), Some("br"));
    assert_eq!(reply.content_type.as_deref(), Some("application/wasm"));
    assert_eq!(reply.header(header::VARY), Some("accept-encoding"));
    assert_eq!(reply.header(header::ETAG), Some(WASM_COPIES_ETAG));
    assert_eq!(reply.cache_control.as_deref(), Some("private, no-cache"));
    assert_eq!(
        reply.header(header::X_CONTENT_TYPE_OPTIONS),
        Some("nosniff")
    );
}

#[tokio::test]
async fn sends_the_gzip_copy_when_br_is_not_wanted() {
    let f = fixture();
    let (_, gz) = precompressed(&f);
    for accept in [
        "gzip",
        "br;q=0, gzip",
        "gzip, br;q=0.5",
        "x-gzip",
        "GZIP;Q=1",
    ] {
        let reply = get_encoded(app(&f.react, Some(&f.rune)), "/rune/app_bg.wasm", accept).await;
        assert_eq!(reply.status, StatusCode::OK, "{accept}");
        assert_eq!(reply.body, gz, "{accept}");
        assert_eq!(
            reply.header(header::CONTENT_ENCODING),
            Some("gzip"),
            "{accept}"
        );
        assert_eq!(
            reply.content_type.as_deref(),
            Some("application/wasm"),
            "{accept}"
        );
        assert_eq!(reply.header(header::ETAG), Some(WASM_COPIES_ETAG), "{accept}");
    }
}

#[tokio::test]
async fn sends_the_only_copy_there_is() {
    let f = fixture();
    std::fs::write(f.rune.join("app_bg.wasm.gz"), b"gz only").expect("gz copy");
    let reply = get_encoded(
        app(&f.react, Some(&f.rune)),
        "/rune/app_bg.wasm",
        "br, gzip",
    )
    .await;
    assert_eq!(reply.body, b"gz only");
    assert_eq!(reply.header(header::CONTENT_ENCODING), Some("gzip"));
}

#[tokio::test]
async fn sends_the_plain_file_without_an_accepted_copy() {
    let f = fixture();
    precompressed(&f);
    for accept in ["identity", "deflate, zstd", "br;q=0, gzip;q=0", "*;q=0"] {
        let reply = get_encoded(app(&f.react, Some(&f.rune)), "/rune/app_bg.wasm", accept).await;
        assert_eq!(reply.body, WASM, "{accept}");
        assert_eq!(reply.header(header::CONTENT_ENCODING), None, "{accept}");
        assert_eq!(
            reply.header(header::VARY),
            Some("accept-encoding"),
            "{accept}"
        );
        assert_eq!(reply.header(header::ETAG), Some(WASM_COPIES_ETAG), "{accept}");
    }
    let reply = get(app(&f.react, Some(&f.rune)), "/rune/app_bg.wasm").await;
    assert_eq!(reply.body, WASM, "no Accept-Encoding");
    assert_eq!(
        reply.header(header::CONTENT_ENCODING),
        None,
        "no Accept-Encoding"
    );
    // A file with no copies beside it.
    let reply = get_encoded(app(&f.react, Some(&f.rune)), "/rune/app.js", "br, gzip").await;
    assert_eq!(reply.body, b"export default 1");
    assert_eq!(reply.header(header::CONTENT_ENCODING), None);
    assert_eq!(reply.header(header::ETAG), Some(APP_JS_ETAG));
}

#[test]
fn ranks_the_accepted_encodings() {
    let accepted = |value: &str| {
        let mut headers = HeaderMap::new();
        headers.insert(header::ACCEPT_ENCODING, value.parse().expect("header"));
        accepted_encodings(&headers)
    };
    assert_eq!(
        accepted("gzip, deflate, br, zstd"),
        [Encoding::Br, Encoding::Gzip]
    );
    assert_eq!(
        accepted("gzip;q=1, br;q=0.8"),
        [Encoding::Gzip, Encoding::Br]
    );
    assert_eq!(accepted("*"), [Encoding::Br, Encoding::Gzip]);
    assert_eq!(accepted("br;q=0, *"), [Encoding::Gzip]);
    assert_eq!(accepted("gzip;q=abc, br"), [Encoding::Br]);
    assert!(accepted("identity").is_empty());
    assert!(accepted_encodings(&HeaderMap::new()).is_empty());
}

#[tokio::test]
async fn the_compression_layer_leaves_a_precompressed_copy_alone() {
    use std::io::Read as _;
    let f = fixture();
    let (br, gz) = precompressed(&f);
    std::fs::write(f.rune.join("big.js"), "x".repeat(4096)).expect("big js");
    let served = layer(react_router(&f.react), RuneClient::Dir(f.rune.clone()))
        .layer(static_compression_layer());
    for (accept, body, encoding) in [("gzip, br", &br, "br"), ("gzip", &gz, "gzip")] {
        let reply = get_encoded(served.clone(), "/rune/app_bg.wasm", accept).await;
        assert_eq!(reply.body, *body, "{accept}");
        let encodings: Vec<_> = reply
            .headers
            .get_all(header::CONTENT_ENCODING)
            .iter()
            .collect();
        assert_eq!(encodings, [encoding], "{accept}");
        assert_eq!(
            reply.headers.get_all(header::VARY).iter().count(),
            1,
            "{accept}"
        );
    }
    // A file with no copy is still gzipped on the fly, as before.
    let reply = get_encoded(served.clone(), "/rune/big.js", "gzip, br").await;
    assert_eq!(reply.header(header::CONTENT_ENCODING), Some("gzip"));
    assert_eq!(reply.header(header::VARY), Some("accept-encoding"));
    let mut plain = String::new();
    flate2::read::GzDecoder::new(reply.body.as_slice())
        .read_to_string(&mut plain)
        .expect("gunzip");
    assert_eq!(plain, "x".repeat(4096));
}

#[tokio::test]
async fn a_matching_tag_gets_304_whatever_the_encoding() {
    let f = fixture();
    let (br, _) = precompressed(&f);
    let served = app(&f.react, Some(&f.rune));
    let conditional = |accept: &str, tag: &str| {
        Request::get("/rune/app_bg.wasm")
            .header(header::ACCEPT_ENCODING, accept)
            .header(header::IF_NONE_MATCH, tag)
            .body(Body::empty())
            .expect("request")
    };
    for accept in ["br", "gzip", "identity"] {
        let reply = send(served.clone(), conditional(accept, WASM_COPIES_ETAG)).await;
        assert_eq!(reply.status, StatusCode::NOT_MODIFIED, "{accept}");
        assert!(reply.body.is_empty(), "{accept}");
        assert_eq!(reply.header(header::ETAG), Some(WASM_COPIES_ETAG), "{accept}");
        assert_eq!(
            reply.header(header::VARY),
            Some("accept-encoding"),
            "{accept}"
        );
        assert_eq!(reply.header(header::CONTENT_ENCODING), None, "{accept}");
        assert_eq!(
            reply.cache_control.as_deref(),
            Some("private, no-cache"),
            "{accept}"
        );
    }
    // The tag of the wasm alone: from before it had copies.
    let reply = send(served.clone(), conditional("br", WASM_ETAG)).await;
    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(reply.body, br);
}

#[tokio::test]
async fn hashes_a_file_once_per_version() {
    let f = fixture();
    let served = app(&f.react, Some(&f.rune));
    let path = f.rune.join("app.js");
    let set_modified = |at: std::time::SystemTime| {
        std::fs::File::options()
            .write(true)
            .open(&path)
            .expect("open app.js")
            .set_modified(at)
            .expect("set modified");
    };
    let first = get(served.clone(), "/rune/app.js").await;
    assert_eq!(first.header(header::ETAG), Some(APP_JS_ETAG));
    let modified = std::fs::metadata(&path)
        .and_then(|meta| meta.modified())
        .expect("modified");
    // Same length and modified time: the cached tag stands, so the new bytes
    // were not hashed.
    std::fs::write(&path, "export default 2").expect("rewrite app.js");
    set_modified(modified);
    let cached = get(served.clone(), "/rune/app.js").await;
    assert_eq!(cached.body, b"export default 2");
    assert_eq!(cached.header(header::ETAG), Some(APP_JS_ETAG));
    // A new modified time is a new version.
    set_modified(modified + std::time::Duration::from_secs(1));
    let changed = get(served.clone(), "/rune/app.js").await;
    assert_eq!(changed.header(header::ETAG), Some(APP_JS_2_ETAG));
}

#[tokio::test]
async fn sends_the_embedded_br_copy() {
    let f = fixture();
    let reply = get_encoded(embedded_app(&f.react), "/rune/app_bg.wasm", "gzip, br").await;
    assert_eq!(reply.body, b"embedded br");
    assert_eq!(reply.header(header::CONTENT_ENCODING), Some("br"));
    assert_eq!(reply.content_type.as_deref(), Some("application/wasm"));
    assert_eq!(reply.header(header::ETAG), Some("W/\"feb17d36801ab78bb7e2b6558e89ad0c0745d43550575de9744539bae1199679\""));
    let reply = get_encoded(embedded_app(&f.react), "/rune/app_bg.wasm", "gzip").await;
    assert_eq!(reply.body, WASM);
    assert_eq!(reply.header(header::CONTENT_ENCODING), None);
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
