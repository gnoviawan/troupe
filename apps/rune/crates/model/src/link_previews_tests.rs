use super::*;

fn texts(parts: &[LinkSegment]) -> Vec<&str> {
    parts
        .iter()
        .map(|p| match p {
            LinkSegment::Text(t) | LinkSegment::Link(t) => t.as_str(),
        })
        .collect()
}

#[test]
fn bare_urls_split_and_trailing_punctuation_stays_text() {
    let parts = split_links("see https://example.com/a). and http://www.x.dev/b, now");
    assert_eq!(
        parts,
        vec![
            LinkSegment::Text("see ".into()),
            LinkSegment::Link("https://example.com/a".into()),
            LinkSegment::Text("). and ".into()),
            LinkSegment::Link("http://www.x.dev/b".into()),
            LinkSegment::Text(", now".into()),
        ]
    );
    assert_eq!(
        texts(&parts).concat(),
        "see https://example.com/a). and http://www.x.dev/b, now"
    );
}

#[test]
fn balanced_closers_and_unicode_stay_in_the_url() {
    assert_eq!(
        trim_url_candidate("https://x.dev/a_(b))"),
        "https://x.dev/a_(b)"
    );
    assert_eq!(trim_url_candidate("https://x.dev/é…"), "https://x.dev/é");
    assert_eq!(trim_url_candidate("https://x.dev/a))"), "https://x.dev/a");
}

#[test]
fn only_http_urls_with_hosts_count() {
    assert!(is_http_url("HTTPS://Example.com/x"));
    assert!(!is_http_url("ftp://example.com/x"));
    assert!(is_http_url("https:///x"), "WHATWG URL parsing treats the path as the host, as React does");
    assert!(!is_http_url("https://"));
    assert_eq!(
        split_links("go xhttps://example.com or https://"),
        vec![LinkSegment::Text(
            "go xhttps://example.com or https://".into()
        )]
    );
}

#[test]
fn several_links_split_and_composer_sentinels_stop_one() {
    assert_eq!(
        split_links("a http://a.dev b https://b.dev/x"),
        vec![
            LinkSegment::Text("a ".into()),
            LinkSegment::Link("http://a.dev".into()),
            LinkSegment::Text(" b ".into()),
            LinkSegment::Link("https://b.dev/x".into()),
        ]
    );
    assert_eq!(
        split_links("https://a.dev\u{E000}skill\u{E001}")[0],
        LinkSegment::Link("https://a.dev".into())
    );
}

#[test]
fn short_urls_follow_the_react_scheme_length_gate() {
    assert_eq!(split_links("http://a"), vec![LinkSegment::Text("http://a".to_owned())]);
    assert_eq!(split_links("https://a"), vec![LinkSegment::Link("https://a".to_owned())]);
    assert_eq!(split_links("https://"), vec![LinkSegment::Text("https://".to_owned())]);
}

#[test]
fn invalid_urls_have_no_loggable_host() {
    assert_eq!(link_host("https://example.com:4443/x").as_deref(), Some("example.com"));
    assert_eq!(link_host("not a url"), None);
    assert_eq!(link_host_label("not a url"), "not a url");
}

#[test]
fn cache_deduplicates_inflight_and_evicts_the_first_settled_entry() {
    let mut cache = LinkPreviews::default();
    assert!(cache.begin("https://a.dev/"));
    assert!(!cache.begin("https://a.dev/"));
    assert_eq!(cache.peek("https://a.dev/"), Peek::Loading);
    cache.settle("https://a.dev/", None);
    assert_eq!(cache.peek("https://a.dev/"), Peek::Miss);
    assert!(!cache.begin("https://a.dev/"));
    for n in 0..LinkPreviews::MAX_ENTRIES {
        let url = format!("https://{n}.dev/");
        cache.begin(&url);
        cache.settle(&url, None);
    }
    assert_eq!(cache.len(), LinkPreviews::MAX_ENTRIES);
    cache.begin("https://new.dev/");
    cache.settle("https://new.dev/", None);
    assert_eq!(cache.len(), LinkPreviews::MAX_ENTRIES);
    assert_eq!(
        cache.peek("https://a.dev/"),
        Peek::Unknown,
        "the first settled entry left"
    );
    assert!(
        !cache.begin("https://a.dev/"),
        "eviction alone does not clear the attempt while its chip may still be rendered"
    );
    cache.release_attempt("https://a.dev/");
    assert!(
        cache.begin("https://a.dev/"),
        "unmounting releases the attempt, so a newly reported chip can resolve again"
    );
}

#[test]
fn requeue_inflight_frees_the_cap_without_losing_the_requests() {
    let mut cache = LinkPreviews::default();
    for n in 0..6 {
        assert!(cache.enqueue(&format!("https://{n}.dev/")));
    }
    let first = cache.start_queued(4);
    assert_eq!(cache.inflight_len(), 4);
    assert_eq!(cache.queued_len(), 2);

    cache.requeue_inflight();
    assert_eq!(cache.inflight_len(), 0);
    assert_eq!(cache.queued_len(), 6);
    let restarted = cache.start_queued(4);
    assert_eq!(restarted.len(), 4);
    assert!(first.iter().all(|url| restarted.contains(url)));
    assert_eq!(cache.queued_len(), 2);
}

#[test]
fn queued_requests_start_only_up_to_the_cap() {
    let mut cache = LinkPreviews::default();
    for n in 0..10 {
        assert!(cache.enqueue(&format!("https://{n}.dev/")));
    }
    assert!(!cache.enqueue("https://0.dev/"));
    let first = cache.start_queued(4);
    assert_eq!(first.len(), 4);
    assert_eq!(cache.inflight_len(), 4);
    assert_eq!(cache.queued_len(), 6);
    assert!(cache.start_queued(4).is_empty());
    cache.settle(&first[0], None);
    let next = cache.start_queued(4);
    assert_eq!(next, vec!["https://4.dev/".to_owned()]);
    assert_eq!(cache.inflight_len(), 4);
}

#[test]
fn chip_labels_follow_the_react_fallback_order() {
    let preview = LinkPreview {
        url: "https://final.dev/".into(),
        title: Some("A page".into()),
        site_name: Some("A site".into()),
        icon_data_uri: None,
    };
    assert_eq!(
        chip_label("https://www.example.com/x", Peek::Ready(&preview), true),
        "A page"
    );
    let site = LinkPreview {
        title: None,
        ..preview.clone()
    };
    assert_eq!(
        chip_label("https://www.example.com/x", Peek::Ready(&site), true),
        "A site"
    );
    let bare = LinkPreview {
        title: None,
        site_name: None,
        ..preview
    };
    assert_eq!(
        chip_label("https://www.example.com/x", Peek::Ready(&bare), true),
        "example.com"
    );
    assert_eq!(
        chip_label("https://www.example.com/x", Peek::Loading, true),
        "example.com"
    );
    assert_eq!(
        chip_label("https://www.example.com/x", Peek::Miss, true),
        "https://www.example.com/x"
    );
    assert_eq!(
        chip_label("https://www.example.com/x", Peek::Loading, false),
        "https://www.example.com/x"
    );
}
