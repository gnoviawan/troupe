//! Properties for the embedded assets' validators and cache policy (#3012, P1.3n), from
//! 439872b72 (#1243): embedded shell and PWA files carry a weak ETag and answer a matching
//! `If-None-Match` with an empty 304, so they stop re-downloading on every launch.
//!
//! The oracle is RFC 9110: an `If-None-Match` value is `*` or a comma-separated list of entity
//! tags, each an optional `W/` and a quoted opaque part whose characters may include commas;
//! a list matches when any tag's opaque part equals the resource's (weak comparison).

use proptest::prelude::*;
use proptest::sample::select;

use super::{
    cache_control, if_none_match_names, is_vite_hashed_asset_path, opaque_tags, HeaderMap,
    HeaderValue,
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
            super::header::IF_NONE_MATCH,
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
