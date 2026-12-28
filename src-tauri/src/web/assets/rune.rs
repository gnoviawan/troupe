//! The Rune web client: a wasm bundle served at `/rune/`, and the client `/`
//! hands off to whenever a bundle exists.
//!
//! The bundle comes from a directory the operator names (`--rune-web-dir`),
//! or from the copy a `rune-web` build embeds. The directory wins when both
//! exist. The client is on whenever a bundle exists, unless
//! `TROUPE_EXPERIMENTAL_RUNE_CLIENT=false` turns it off. Off, `/rune/*`
//! answers 404 and every `/` request gets the React client. A bundle file's
//! `.br` or `.gz` copy beside it goes to clients that accept that encoding.
//!
//! The choice of client is per device, kept in the `troupe_ui` cookie. With
//! no cookie `/` redirects to `/rune/` (keeping the other query pairs) when
//! the bundle has an `index.html`. `/?ui=react` keeps this device on the
//! React client for a year, `/?ui=react&fallback=1` only for this browser
//! session (the boot-failure path), and `/?ui=rune` switches back to Rune.
//! The cookie only picks which static client loads; it never takes part in
//! authentication.

use std::borrow::Cow;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::{header, HeaderMap, HeaderValue, Method, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Redirect, Response};
use axum::Router;
use parking_lot::Mutex;
use percent_encoding::percent_decode_str;

use super::{is_contained_bundle_path, BundleFile};

/// Where the client is mounted. The trailing `/` matters: the bundle's
/// `index.html` loads its script and wasm by relative URL.
pub const MOUNT: &str = "/rune/";

/// The cookie that keeps a device's client choice.
pub const UI_COOKIE: &str = "troupe_ui";

/// `Set-Cookie` that picks Rune on this device for a year.
const SET_RUNE_COOKIE: &str = "troupe_ui=rune; Path=/; Max-Age=31536000; SameSite=Lax; HttpOnly";

/// `Set-Cookie` that keeps React on this device for a year, from `?ui=react`.
const SET_REACT_COOKIE: &str = "troupe_ui=react; Path=/; Max-Age=31536000; SameSite=Lax; HttpOnly";

/// `Set-Cookie` that keeps React for this browser session only, from
/// `?ui=react&fallback=1`. A session cookie carries no `Max-Age`/`Expires`.
const SET_REACT_SESSION_COOKIE: &str = "troupe_ui=react; Path=/; SameSite=Lax; HttpOnly";

/// Where `/rune/` reads its bundle from, resolved once at startup.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum RuneClient {
    /// No bundle, or turned off: `/rune/*` is 404.
    #[default]
    Off,
    /// A bundle directory on disk (`--rune-web-dir`), absolute.
    Dir(PathBuf),
    /// The bundle a `rune-web` build embeds.
    Embedded,
}

impl RuneClient {
    /// `disabled` is the off switch; `dir` the operator's bundle directory.
    /// With neither, the embedded bundle is used when this build has one.
    pub fn resolve(disabled: bool, dir: Option<PathBuf>) -> Self {
        resolve_with(disabled, dir, embedded_bundle_ready())
    }

    pub fn is_on(&self) -> bool {
        !matches!(self, Self::Off)
    }
}

fn resolve_with(disabled: bool, dir: Option<PathBuf>, embedded: bool) -> RuneClient {
    match (disabled, dir) {
        (true, _) => RuneClient::Off,
        (false, Some(dir)) => RuneClient::Dir(dir),
        (false, None) if embedded => RuneClient::Embedded,
        (false, None) => RuneClient::Off,
    }
}

#[cfg(rune_web_bundle_missing)]
compile_error!(
    "the rune-web feature is on but apps/rune/target/web-troupe/index.html is missing: build \
     the bundle with the pinned Rune checkout's scripts/web-build.sh troupe-web --out \
     target/web-troupe (in apps/rune) and copy crates/web/index.html beside it"
);

/// The Rune web bundle, built by the pinned Rune checkout's
/// `scripts/web-build.sh troupe-web --out target/web-troupe` in `apps/rune`.
/// A release build with the feature and no bundle fails in `build.rs`.
#[cfg(feature = "rune-web")]
#[derive(rust_embed::Embed)]
#[folder = "../apps/rune/target/web-troupe/"]
#[allow_missing = true]
struct EmbeddedBundle;

/// Whether this build embeds a Rune bundle with a non-empty `index.html`.
pub fn embedded_bundle_ready() -> bool {
    read_embedded("index.html").is_some_and(|file| !file.data.is_empty())
}

#[cfg(feature = "rune-web")]
fn read_embedded(path: &str) -> Option<BundleFile> {
    let file = EmbeddedBundle::get(path)?;
    Some(BundleFile {
        mime: super::bundle_mime(path),
        opaque: super::hex(&file.metadata.sha256_hash()),
        data: file.data,
    })
}

#[cfg(not(feature = "rune-web"))]
fn read_embedded(_path: &str) -> Option<BundleFile> {
    None
}

/// A bundle source the middleware reads files from.
#[derive(Clone)]
enum Source {
    Dir(Arc<DirBundle>),
    Embedded(fn(&str) -> Option<BundleFile>),
}

impl Source {
    fn of(client: RuneClient) -> Option<Self> {
        match client {
            RuneClient::Off => None,
            RuneClient::Dir(dir) => Some(Self::dir(dir)),
            RuneClient::Embedded => Some(Self::Embedded(read_embedded)),
        }
    }

    fn dir(root: PathBuf) -> Self {
        Self::Dir(Arc::new(DirBundle {
            root,
            tags: Mutex::new(HashMap::new()),
        }))
    }

    /// The unquoted tag of `path`'s current content, or `None` when the
    /// bundle has no such file.
    fn opaque(&self, path: &str) -> Option<String> {
        match self {
            Self::Dir(dir) => dir.opaque(path),
            Self::Embedded(read) => read(path).map(|file| file.opaque),
        }
    }

    /// The unquoted tag a response for `path` carries: of the file and its
    /// compressed copies together. A copy is written after its file, so for a
    /// while it is of another build. A tag of the file alone would then name
    /// the old copy, and go on naming it once the new one is there.
    fn tag(&self, path: &str) -> Option<String> {
        use sha2::Digest as _;
        let own = self.opaque(path)?;
        let copies = Encoding::PREFERRED.map(|encoding| {
            self.opaque(&format!("{path}.{}", encoding.extension()))
        });
        if copies.iter().all(Option::is_none) {
            return Some(own);
        }
        let [br, gz] = copies.map(Option::unwrap_or_default);
        Some(super::hex(&sha2::Sha256::digest(format!("{own} {br} {gz}"))))
    }

    fn data(&self, path: &str) -> Option<Cow<'static, [u8]>> {
        match self {
            Self::Dir(dir) => {
                let full = contained_file(&dir.root, path)?;
                std::fs::read(full).ok().map(Cow::Owned)
            }
            Self::Embedded(read) => read(path).map(|file| file.data),
        }
    }

    /// Whether this source has an `index.html`, so `/` has a page to hand off
    /// to. A directory without one (a typo'd, empty or half-written bundle)
    /// keeps the default on React instead of sending every device to a 404.
    /// A directory is only stat'd: this runs on every `/` request. Like
    /// [`contained_file`], a symlinked `index.html` does not count.
    fn ready(&self) -> bool {
        match self {
            Self::Dir(dir) => std::fs::symlink_metadata(dir.root.join("index.html"))
                .is_ok_and(|meta| meta.is_file()),
            Self::Embedded(read) => read("index.html").is_some(),
        }
    }
}

/// Put the Rune routes in front of `router`, so the React SPA fallback never
/// answers a `/rune/*` path.
pub fn layer<S>(router: Router<S>, client: RuneClient) -> Router<S>
where
    S: Clone + Send + Sync + 'static,
{
    layer_with(router, Source::of(client))
}

fn layer_with<S>(router: Router<S>, source: Option<Source>) -> Router<S>
where
    S: Clone + Send + Sync + 'static,
{
    router.layer(middleware::from_fn_with_state(source, entry))
}

async fn entry(State(source): State<Option<Source>>, request: Request, next: Next) -> Response {
    let path = request.uri().path();
    if path == "/rune" || path.starts_with(MOUNT) {
        let Some(source) = source else {
            return not_found();
        };
        let Some(raw) = path.strip_prefix(MOUNT) else {
            return redirect_to_mount(request.uri().query());
        };
        let Some(file) = decode_bundle_path(raw) else {
            return not_found();
        };
        let response = bundle_response(&source, request.method(), &file, request.headers());
        if response.status() == StatusCode::NOT_FOUND {
            tracing::warn!(target: "termul::web::rune", "Rune web bundle has no such file");
        }
        return response;
    }
    if path == "/" && matches!(*request.method(), Method::GET | Method::HEAD) {
        let query = request.uri().query();
        match ui_param(query) {
            Some(Ui::React) => {
                let fallback = fallback_param(query);
                if fallback {
                    tracing::debug!(
                        target: "termul::web::rune",
                        "Rune web client could not start in a browser; keeping the classic \
                         client for this session"
                    );
                }
                let cookie = if fallback {
                    SET_REACT_SESSION_COOKIE
                } else {
                    SET_REACT_COOKIE
                };
                let mut response = next.run(request).await;
                response
                    .headers_mut()
                    .append(header::SET_COOKIE, HeaderValue::from_static(cookie));
                return response;
            }
            Some(Ui::Rune) if source.is_some() => {
                let mut response = redirect_to_mount(query);
                response.headers_mut().append(
                    header::SET_COOKIE,
                    HeaderValue::from_static(SET_RUNE_COOKIE),
                );
                return response;
            }
            // `?ui=rune` with the client off falls through to React below.
            // A configured bundle without index.html has nothing to hand off
            // to, so the default stays on React too.
            _ if source.as_ref().is_some_and(Source::ready)
                && !cookie_picks_react(request.headers()) =>
            {
                return redirect_to_mount(query);
            }
            _ => {}
        }
    }
    next.run(request).await
}

fn not_found() -> Response {
    (StatusCode::NOT_FOUND, "404 Not Found").into_response()
}

/// A redirect to the Rune mount that keeps the request's other query pairs —
/// a push deep link's `host`/`chat` must survive the handoff — minus the
/// client markers. It depends on the cookie, so no cache may keep it.
fn redirect_to_mount(query: Option<&str>) -> Response {
    let location = match query_without_client_markers(query) {
        Some(rest) => format!("{MOUNT}?{rest}"),
        None => MOUNT.to_string(),
    };
    let mut response = Redirect::temporary(&location).into_response();
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ui {
    Rune,
    React,
}

/// The first `ui=` pair of the query string, when it names a client.
fn ui_param(query: Option<&str>) -> Option<Ui> {
    let value = query?
        .split('&')
        .find_map(|pair| pair.strip_prefix("ui="))?;
    match value {
        "rune" => Some(Ui::Rune),
        "react" => Some(Ui::React),
        _ => None,
    }
}

/// Whether the query string carries `fallback=1`, the marker the Rune page
/// adds when its wasm cannot start in this browser. It makes the React choice
/// last for this session only, so a broken Rune bundle does not strand the
/// device.
fn fallback_param(query: Option<&str>) -> bool {
    query
        .map(|query| query.split('&').any(|pair| pair == "fallback=1"))
        .unwrap_or(false)
}

/// The query string without the `ui=` and `fallback=` pairs, still in its
/// original order and encoding, or `None` when nothing else is left.
fn query_without_client_markers(query: Option<&str>) -> Option<String> {
    let rest: Vec<&str> = query?
        .split('&')
        .filter(|pair| !pair.is_empty())
        .filter(|pair| !pair.starts_with("ui=") && !pair.starts_with("fallback="))
        .collect();
    (!rest.is_empty()).then(|| rest.join("&"))
}

/// Whether a `Cookie` header carries `troupe_ui=react`.
fn cookie_picks_react(headers: &HeaderMap) -> bool {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
        .any(|(name, value)| name == UI_COOKIE && value == "react")
}

/// The bundle-relative file a `/rune/<raw>` URL names, with each segment
/// percent-decoded. `None` for a segment that is empty, `.` or `..` once
/// decoded, or that decodes to a separator, a drive colon, NUL or invalid
/// UTF-8. An empty `raw` is the index.
fn decode_bundle_path(raw: &str) -> Option<String> {
    if raw.is_empty() {
        return Some(String::new());
    }
    let mut segments = Vec::new();
    for segment in raw.split('/') {
        let decoded = percent_decode_str(segment).decode_utf8().ok()?;
        if matches!(&*decoded, "" | "." | "..") || decoded.contains(['/', '\\', ':', '\0']) {
            return None;
        }
        segments.push(decoded.into_owned());
    }
    let path = segments.join("/");
    is_contained_bundle_path(&path).then_some(path)
}

/// `GET`/`HEAD` of one bundle file. The tag names the file's content and its
/// copies' ([`Source::tag`]), so it is the same for every encoding and a `304`
/// needs no body read. A `br` or
/// `gzip` copy beside the file (`app_bg.wasm.br`) is sent as is when the
/// client accepts it; without one the plain file goes out and the router's
/// compression layer may still gzip it, which it never does to a body that
/// already has a `Content-Encoding`.
fn bundle_response(source: &Source, method: &Method, path: &str, request: &HeaderMap) -> Response {
    if !matches!(*method, Method::GET | Method::HEAD) {
        return StatusCode::METHOD_NOT_ALLOWED.into_response();
    }
    let path = if path.is_empty() {
        super::INDEX_HTML
    } else {
        path
    };
    let Some(opaque) = source.tag(path) else {
        return not_found();
    };
    let opaque = format!("\"{opaque}\"");
    let mut response = if super::if_none_match_names(request, &opaque) {
        super::not_modified()
    } else {
        let precompressed = accepted_encodings(request)
            .into_iter()
            .find_map(|encoding| {
                let data = source.data(&format!("{path}.{}", encoding.extension()))?;
                Some((Some(encoding), data))
            });
        let Some((encoding, data)) =
            precompressed.or_else(|| source.data(path).map(|data| (None, data)))
        else {
            return not_found();
        };
        let mut response = (
            [(
                header::CONTENT_TYPE,
                HeaderValue::from_static(super::bundle_mime(path)),
            )],
            Body::from(data),
        )
            .into_response();
        if let Some(encoding) = encoding {
            response.headers_mut().insert(
                header::CONTENT_ENCODING,
                HeaderValue::from_static(encoding.token()),
            );
        }
        response
    };
    let headers = response.headers_mut();
    super::revalidate_bundle_file(headers, &opaque);
    headers.insert(header::VARY, HeaderValue::from_static("accept-encoding"));
    response
}

/// A precompressed copy a bundle file may have beside it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Encoding {
    Br,
    Gzip,
}

impl Encoding {
    /// Best first, for clients that weigh both the same.
    const PREFERRED: [Self; 2] = [Self::Br, Self::Gzip];

    fn token(self) -> &'static str {
        match self {
            Self::Br => "br",
            Self::Gzip => "gzip",
        }
    }

    fn extension(self) -> &'static str {
        match self {
            Self::Br => "br",
            Self::Gzip => "gz",
        }
    }

    fn names(self, token: &str) -> bool {
        token.eq_ignore_ascii_case(self.token())
            || (self == Self::Gzip && token.eq_ignore_ascii_case("x-gzip"))
    }
}

/// The encodings in [`Encoding::PREFERRED`] that `Accept-Encoding` allows,
/// highest weight first. `q=0` refuses one; `*` stands for any not named.
fn accepted_encodings(request: &HeaderMap) -> Vec<Encoding> {
    let mut wildcard = None;
    let mut weights = [None; 2];
    let items = request
        .get_all(header::ACCEPT_ENCODING)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','));
    for item in items {
        let mut params = item.split(';');
        let token = params.next().unwrap_or_default().trim();
        let weight = match params.find_map(|param| {
            let (name, value) = param.split_once('=')?;
            name.trim().eq_ignore_ascii_case("q").then_some(value)
        }) {
            Some(value) => match value.trim().parse::<f32>() {
                Ok(weight) => weight,
                Err(_) => continue,
            },
            None => 1.0,
        };
        if token == "*" {
            wildcard = Some(weight);
        } else if let Some(at) = Encoding::PREFERRED.iter().position(|e| e.names(token)) {
            weights[at] = Some(weight);
        }
    }
    let mut accepted: Vec<(Encoding, f32)> = Encoding::PREFERRED
        .into_iter()
        .zip(weights)
        .filter_map(|(encoding, weight)| {
            let weight = weight.or(wildcard)?;
            (weight > 0.0).then_some((encoding, weight))
        })
        .collect();
    accepted.sort_by(|a, b| b.1.total_cmp(&a.1));
    accepted.into_iter().map(|(encoding, _)| encoding).collect()
}

/// A `--rune-web-dir` bundle, with each file's content hash kept per version
/// so a request costs a `stat`, not a read and hash of a 40 MB wasm.
struct DirBundle {
    root: PathBuf,
    tags: Mutex<HashMap<String, Tag>>,
}

/// A file's hash and the version it was taken from. A file rewritten with
/// the same modified time and length keeps its old tag.
struct Tag {
    modified: SystemTime,
    len: u64,
    opaque: String,
}

impl DirBundle {
    fn opaque(&self, path: &str) -> Option<String> {
        let full = contained_file(&self.root, path)?;
        let meta = std::fs::metadata(&full)
            .ok()
            .filter(|meta| meta.is_file())?;
        let Ok(modified) = meta.modified() else {
            return hash_file(&full);
        };
        let len = meta.len();
        if let Some(tag) = self.tags.lock().get(path) {
            if tag.modified == modified && tag.len == len {
                return Some(tag.opaque.clone());
            }
        }
        let opaque = hash_file(&full)?;
        self.tags.lock().insert(
            path.to_string(),
            Tag {
                modified,
                len,
                opaque: opaque.clone(),
            },
        );
        Some(opaque)
    }
}

fn hash_file(full: &Path) -> Option<String> {
    use sha2::Digest as _;
    let mut hasher = sha2::Sha256::new();
    std::io::copy(&mut std::fs::File::open(full).ok()?, &mut hasher).ok()?;
    Some(super::hex(&hasher.finalize()))
}

/// `path` under `root`. Every component below `root` must be a real entry,
/// not a symlink, so a link inside the bundle directory cannot expose a file
/// outside it. `root` itself may be a link.
fn contained_file(root: &Path, path: &str) -> Option<PathBuf> {
    if !is_contained_bundle_path(path) {
        return None;
    }
    let mut full = root.to_path_buf();
    for part in path.split('/') {
        full.push(part);
        if std::fs::symlink_metadata(&full)
            .ok()?
            .file_type()
            .is_symlink()
        {
            return None;
        }
    }
    Some(full)
}

#[cfg(test)]
mod cache_props_tests;
#[cfg(test)]
mod tests;
