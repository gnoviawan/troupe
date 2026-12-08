use model::acp::types::Role;
use model::link_previews::LinkPreviews;
use serde_json::json;

use super::*;

fn message_with_id(id: &str, role: Role, text: &str, streaming: bool) -> ChatMessage {
    serde_json::from_value(json!({
        "id": id,
        "role": match role { Role::User => "user", Role::Agent => "agent", Role::Thought => "thought" },
        "blocks": [{ "type": "text", "text": text }],
        "streaming": streaming,
        "timestamp": 1.0,
    }))
    .expect("message")
}

fn message(role: Role, text: &str, streaming: bool) -> ChatMessage {
    message_with_id("m", role, text, streaming)
}

#[test]
fn scan_finds_user_bare_links_and_settled_agent_bare_links_only() {
    let mut scan = LinkScan::default();
    let messages = [
        message_with_id("user", Role::User, "see https://user.dev/a.", false),
        message_with_id(
            "pill",
            Role::User,
            &format!(
                "{} plain",
                ui::composer::Pill::File {
                    display: "https://inside-pill.dev/file".into(),
                    abs_path: "/tmp/file".into(),
                }
                .token()
            ),
            false,
        ),
        message_with_id(
            "agent",
            Role::Agent,
            "reply https://agent.dev/x and [mine](https://explicit.dev/)",
            false,
        ),
        message_with_id(
            "streaming",
            Role::Agent,
            "streaming https://skip.dev/",
            true,
        ),
        message_with_id("thought", Role::Thought, "https://thought.dev/", false),
    ];
    for message in &messages {
        scan.scan_message("chat-1", message, true);
    }
    let urls = scan.take_rendered().entered;
    assert!(urls.contains("https://user.dev/a"));
    assert!(urls.contains("https://agent.dev/x"));
    assert!(!urls.contains("https://explicit.dev/"));
    assert!(!urls.contains("https://skip.dev/"));
    assert!(!urls.contains("https://thought.dev/"));
    assert!(!urls.contains("https://inside-pill.dev/file"));
}

#[test]
fn scanning_the_same_message_version_twice_does_not_parse_it_again() {
    let mut scan = LinkScan::default();
    let user = message(Role::User, "see https://user.dev/a.", false);
    scan.scan_message("chat-1", &user, true);
    scan.scan_message("chat-1", &user, true);
    assert_eq!(scan.parsed(), 1);

    let mut agent = message(Role::Agent, "reply https://agent.dev/x", true);
    scan.scan_message("chat-1", &agent, true);
    scan.scan_message("chat-1", &agent, true);
    assert_eq!(
        scan.parsed(),
        1,
        "a streaming reply has nothing to resolve yet"
    );

    agent.streaming = false;
    scan.scan_message("chat-1", &agent, true);
    scan.scan_message("chat-1", &agent, true);
    assert_eq!(scan.parsed(), 2, "settling the same content parses it once");
    assert!(scan.take_rendered().entered.contains("https://agent.dev/x"));
}

#[test]
fn staying_rendered_does_not_reenter_but_leaving_and_returning_does() {
    let mut scan = LinkScan::default();
    let user = message_with_id("links", Role::User, "see https://user.dev/a.", false);
    scan.scan_message("chat-1", &user, true);
    assert_eq!(scan.take_rendered().entered.len(), 1);

    scan.scan_message("chat-1", &user, true);
    assert!(
        scan.take_rendered().entered.is_empty(),
        "staying on screen does not requeue it"
    );
    assert!(
        scan.take_rendered().entered.is_empty(),
        "a poll before the next render keeps the active set"
    );
    scan.scan_message("chat-1", &user, true);
    assert!(scan.take_rendered().entered.is_empty());

    scan.scan_message(
        "chat-1",
        &message_with_id("plain", Role::User, "plain", false),
        true,
    );
    let left = scan.take_rendered();
    assert!(
        left.entered.is_empty(),
        "the plain row has no link to queue"
    );
    assert!(
        left.left.contains("https://user.dev/a"),
        "the link row left the visible report"
    );
    scan.scan_message("chat-1", &user, true);
    assert!(
        scan.take_rendered().entered.contains("https://user.dev/a"),
        "returning to the row reports it again"
    );
    assert_eq!(
        scan.parsed(),
        3,
        "an unmounted row's scan entry was dropped"
    );
}

#[test]
fn mounted_scans_enter_without_replacing_the_visible_snapshot() {
    let mut scan = LinkScan::default();
    scan.scan_message(
        "chat-1",
        &message_with_id("mounted", Role::User, "https://mounted.dev/", false),
        false,
    );
    let first = scan.take_rendered();
    assert!(first.entered.contains("https://mounted.dev/"));
    assert!(first.left.is_empty());

    scan.scan_message(
        "chat-1",
        &message_with_id("visible", Role::User, "https://visible.dev/", false),
        true,
    );
    let snapshot = scan.take_rendered();
    assert!(snapshot.entered.contains("https://visible.dev/"));
    assert!(
        snapshot.left.contains("https://mounted.dev/"),
        "the visible snapshot is authoritative"
    );
}

#[test]
fn five_hundred_links_never_have_more_than_four_fetches_inflight() {
    let text = (0..500)
        .map(|n| format!("https://l{n}.dev/"))
        .collect::<Vec<_>>()
        .join(" ");
    let mut scan = LinkScan::default();
    scan.scan_message("chat-1", &message(Role::User, &text, false), true);
    let rendered = scan.take_rendered().entered;
    assert_eq!(rendered.len(), 500);

    let mut cache = LinkPreviews::default();
    let first = preview_sends(&mut cache, &rendered);
    assert_eq!(first.len(), MAX_INFLIGHT);
    assert_eq!(cache.inflight_len(), MAX_INFLIGHT);
    assert_eq!(cache.queued_len(), 500 - MAX_INFLIGHT);
    assert!(preview_sends(&mut cache, &rendered).is_empty());

    cache.settle(&first[0], None);
    let next = preview_sends(&mut cache, &rendered);
    assert_eq!(next.len(), 1);
    assert_eq!(cache.inflight_len(), MAX_INFLIGHT);
}

#[test]
fn five_hundred_visible_links_settle_without_an_eviction_refetch_loop() {
    let text = (0..500)
        .map(|n| format!("https://l{n}.dev/"))
        .collect::<Vec<_>>()
        .join(" ");
    let mut scan = LinkScan::default();
    let user = message(Role::User, &text, false);
    scan.scan_message("chat-1", &user, true);
    let rendered = scan.take_rendered().entered;
    assert_eq!(rendered.len(), 500);

    let mut cache = LinkPreviews::default();
    let mut started = preview_sends(&mut cache, &rendered);
    let mut settled = 0;
    while settled < 500 {
        assert!(cache.inflight_len() <= MAX_INFLIGHT);
        let url = started[settled].clone();
        let evicted = cache.settle(&url, None);
        for old in evicted {
            assert!(
                scan.active_contains(&old),
                "the 500-link row is still visible"
            );
            if !scan.active_contains(&old) {
                cache.release_attempt(&old);
            }
        }
        started.extend(cache.start_queued(MAX_INFLIGHT));
        settled += 1;
    }
    assert_eq!(started.len(), 500);
    assert_eq!(cache.inflight_len(), 0);
    assert_eq!(cache.queued_len(), 0);
    let (mut misses, mut unknowns) = (0, 0);
    for n in 0..500 {
        match cache.peek(&format!("https://l{n}.dev/")) {
            link_previews::Peek::Miss => misses += 1,
            link_previews::Peek::Unknown => unknowns += 1,
            other => panic!("settled link {n} is {other:?}"),
        }
    }
    assert_eq!(misses, LinkPreviews::MAX_ENTRIES);
    assert_eq!(unknowns, 500 - LinkPreviews::MAX_ENTRIES);

    scan.scan_message("chat-1", &user, true);
    let scan_again = scan.take_rendered();
    assert!(
        scan_again.entered.is_empty(),
        "staying visible is not a new mount"
    );
    assert!(
        preview_sends(&mut cache, &rendered).is_empty(),
        "evicted visible links do not requeue"
    );
}

#[test]
fn leaving_the_visible_report_releases_an_evicted_attempt() {
    let mut scan = LinkScan::default();
    let user = message_with_id("links", Role::User, "https://leaf.dev/", false);
    scan.scan_message("chat-1", &user, true);
    let rendered = scan.take_rendered().entered;
    let mut cache = LinkPreviews::default();
    assert_eq!(
        preview_sends(&mut cache, &rendered),
        vec!["https://leaf.dev/".to_owned()]
    );
    cache.settle("https://leaf.dev/", None);
    for n in 0..LinkPreviews::MAX_ENTRIES {
        let url = format!("https://other-{n}.dev/");
        cache.begin(&url);
        cache.settle(&url, None);
    }
    assert_eq!(
        cache.peek("https://leaf.dev/"),
        link_previews::Peek::Unknown
    );
    assert!(
        !cache.enqueue("https://leaf.dev/"),
        "still visible, so eviction does not requeue"
    );

    scan.scan_message(
        "chat-1",
        &message_with_id("plain", Role::User, "plain", false),
        true,
    );
    let left = scan.take_rendered();
    assert!(left.left.contains("https://leaf.dev/"));
    for url in &left.left {
        cache.release_attempt(url);
    }
    scan.scan_message("chat-1", &user, true);
    let returned = scan.take_rendered().entered;
    assert!(returned.contains("https://leaf.dev/"));
    assert_eq!(
        preview_sends(&mut cache, &returned),
        vec!["https://leaf.dev/".to_owned()]
    );
}

#[test]
fn malformed_and_null_replies_settle_as_misses_without_panicking() {
    let mut state = State::default();
    for (name, body) in [("malformed", json!({ "title": 3 })), ("null", Value::Null)] {
        let url = format!("https://{name}.example.com/");
        state.chat.previews.borrow_mut().begin(&url);
        state.link_preview_fetched(url.clone(), Ok(body));
        assert_eq!(
            state.chat.previews.borrow().peek(&url),
            link_previews::Peek::Miss
        );
    }
}
