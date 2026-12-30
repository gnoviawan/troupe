//! Properties for the embedded assets' validators and cache policy (#3012, P1.3n), from
//! 439872b72 (#1243): embedded shell and PWA files carry a weak ETag and answer a matching
//! `If-None-Match` with an empty 304, so they stop re-downloading on every launch.
//!
//! The oracle is RFC 9110: an `If-None-Match` value is `*` or a comma-separated list of entity
//! tags, each an optional `W/` and a quoted opaque part whose characters may include commas;
//! a list matches when any tag's opaque part equals the resource's (weak comparison).

use proptest::prelude::*;
use proptest::sample::select;

use axum::body::Body;
use axum::extract::Request;
use axum::http::{Method, StatusCode};
use axum::middleware::from_fn;
use axum::Router;
use tower::ServiceExt as _;

use super::{
    cache_control, header, if_none_match_names, immutable_asset_cache_headers,
    is_vite_hashed_asset_path, opaque_tags, shell_no_cache_headers, static_compression_layer,
    static_service_from, HeaderMap, HeaderValue,
};

/// The opaque part of a tag, quoted: `etagc` characters (no `"`, no space), commas, `W/` and
/// slashes included.
fn opaque() -> impl Strategy<Value = String> {
    proptest::collection::vec(
        select(&['a', 'f', '0', '9', ',', 'W', '/', '-', '!', '#', '~'][..]),
        0..6,
    )
    .prop_map(|chars| format!("\"{}\"", chars.into_iter().collect::<String>()))
}

/// A tag: weak or strong.
fn tag() -> impl Strategy<Value = (bool, String)> {
    (any::<bool>(), opaque())
}

fn written((weak, opaque): &(bool, String)) -> String {
    if *weak {
        format!("W/{opaque}")
    } else {
        opaque.clone()
    }
}

/// A list of tags joined by commas with optional whitespace on either side.
fn list() -> impl Strategy<Value = (Vec<(bool, String)>, String)> {
    (
        proptest::collection::vec(tag(), 1..5),
        select(&[",", ", ", " ,", " , ", ",\t", "\t,\t"][..]),
        select(&["", " ", "\t"][..]),
    )
        .prop_map(|(tags, sep, edge)| {
            let joined = tags.iter().map(written).collect::<Vec<_>>().join(sep);
            (tags, format!("{edge}{joined}{edge}"))
        })
}

fn headers(values: &[String]) -> HeaderMap {
    let mut map = HeaderMap::new();
    for value in values {
        map.append(
            header::IF_NONE_MATCH,
            HeaderValue::from_str(value).expect("a header value"),
        );
    }
    map
}

proptest! {
    /// An entity-tag list reads back as its tags' opaque parts, in order, whatever the
    /// separators, the weak markers and the commas inside the tags.
    #[test]
    fn an_entity_tag_list_reads_back_as_its_opaque_parts((tags, value) in list()) {
        let read: Vec<&str> = opaque_tags(&value).collect();
        let expected: Vec<&str> = tags.iter().map(|(_, opaque)| opaque.as_str()).collect();
        prop_assert_eq!(read, expected, "{:?}", value);
    }

    /// `If-None-Match` names the resource exactly when a value is `*` or a listed tag's opaque
    /// part equals the resource's, weak or strong, across any number of header lines. Half the
    /// time the resource's tag is one of the listed ones, so matches (commas inside included)
    /// are checked as often as misses.
    #[test]
    fn if_none_match_names_the_resource_by_weak_comparison(
        lines in proptest::collection::vec(prop_oneof![9 => list().prop_map(Some), 1 => Just(None)], 0..3),
        star in select(&["*", " * "][..]),
        own in opaque(),
        pick in any::<proptest::sample::Index>(),
        listed in any::<bool>(),
    ) {
        let all: Vec<&String> = lines.iter().flatten().flat_map(|(tags, _)| tags.iter().map(|(_, opaque)| opaque)).collect();
        let ours = if listed && !all.is_empty() { pick.get(&all).to_string() } else { own };
        let values: Vec<String> = lines.iter().map(|line| line.as_ref().map_or_else(|| star.to_owned(), |(_, v)| v.clone())).collect();
        let expected = lines.iter().any(|line| match line {
            None => true,
            Some((tags, _)) => tags.iter().any(|(_, opaque)| *opaque == ours),
        });
        prop_assert_eq!(if_none_match_names(&headers(&values), &ours), expected, "{:?} against {}", values, ours);
    }

    /// A Vite-hashed asset path is `/assets/...` whose last segment has a dot; the embedded
    /// cache policy pins `assets/` files for a year and revalidates everything else.
    #[test]
    fn hashed_assets_are_pinned_and_everything_else_revalidates(
        prefix in select(&["/assets/", "/assets", "/assetsx/", "/a/assets/", "/", ""][..]),
        middle in select(&["", "dir/", "v1.2/"][..]),
        last in select(&["index-AB12.js", "style.css", "font", "v1.2", ""][..]),
    ) {
        let path = format!("{prefix}{middle}{last}");
        let expected = path.starts_with("/assets/") && path.rsplit('/').next().is_some_and(|l| l.contains('.'));
        prop_assert_eq!(is_vite_hashed_asset_path(&path), expected, "{:?}", path);
        let relative = path.trim_start_matches('/');
        let pinned = cache_control(relative) == HeaderValue::from_static("public, max-age=31536000, immutable");
        prop_assert_eq!(pinned, relative.starts_with("assets/"), "{:?}", relative);
    }
}

const PINNED: &str = "public, max-age=31536000, immutable";
const REVALIDATED: &str = "no-cache, must-revalidate";

/// Files a web bundle can have, and requests for them, for files that are gone and for routes.
const PATHS: [&str; 12] = [
    "index.html",
    "sw.js",
    "manifest.webmanifest",
    "icons/icon.png",
    "assets/index-AB12.js",
    "assets/style-CD34.css",
    "assets/font-EF56.woff2",
    "assets/page-0A1B.html",
    "assets/deep/chunk-9F.js",
    "assets/noext",
    "chat/v1.2",
    "assets",
];

proptest! {
    /// The bundle served from disk, through every layer (#857): what a browser may keep for a
    /// year is the very file the address names. The page that stands in for a missing one, an
    /// error or a part of a file is not, and neither is any page.
    #[test]
    fn only_the_file_itself_is_kept_for_a_year(
        there in proptest::sample::subsequence(PATHS[1..10].to_vec(), 0..9),
        at in select(&PATHS[..]),
        written in select(&["", "/", "?v=1"][..]),
        method in select(&[Method::GET, Method::HEAD, Method::POST][..]),
        range in select(&[None, Some("bytes=0-3"), Some("bytes=999999-")][..]),
        gzip in any::<bool>(),
    ) {
        let dir = tempfile::tempdir().unwrap();
        let text = |path: &str| format!("{path} ").repeat(40);
        for path in there.iter().chain([&"index.html"]) {
            let file = dir.path().join(path);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, text(path)).unwrap();
        }
        let router = Router::new()
            .fallback_service(static_service_from(dir.path()))
            .layer(from_fn(shell_no_cache_headers))
            .layer(from_fn(immutable_asset_cache_headers))
            .layer(static_compression_layer());
        let mut request = Request::builder().method(method.clone()).uri(format!("/{at}{written}"));
        if let Some(range) = range {
            request = request.header(header::RANGE, range);
        }
        if gzip {
            request = request.header(header::ACCEPT_ENCODING, "gzip");
        }
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let (response, body) = runtime.block_on(async {
            let response = router.oneshot(request.body(Body::empty()).unwrap()).await.unwrap();
            let (parts, body) = response.into_parts();
            (parts, axum::body::to_bytes(body, usize::MAX).await.unwrap())
        });
        let header = |name| response.headers.get(name).and_then(|value| value.to_str().ok()).unwrap_or_default();
        let pinned = header(header::CACHE_CONTROL) == PINNED;
        let itself = there.contains(&at) && written != "/";
        let page = header(header::CONTENT_TYPE).starts_with("text/html");
        prop_assert!(!pinned || (itself && !page && response.status == StatusCode::OK), "{:?} is kept", response);
        if page {
            prop_assert_eq!(header(header::CACHE_CONTROL), REVALIDATED);
        }
        if pinned && !gzip && method == Method::GET {
            prop_assert_eq!(body, text(at));
        }
        let whole = itself && method != Method::POST && range.is_none();
        if whole && at.starts_with("assets/") && at.contains('.') && !at.ends_with(".html") {
            prop_assert!(pinned, "{:?} is not kept", response);
        }
    }
}
