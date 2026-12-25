//! A missing older-page route reads the full transcript once. A failed full
//! read stays an error. A failed page read stays an error too.

use client::ws::Command;
use model::acp::window::PayloadRead;
use model::acp::Effect;
use model::remote_cache::{CachedChatMessage, CachedMessageRole};
use serde_json::json;
use troupe_protocol::ws::{AuthHost, Route, RouteKind, RouteSource, WsError, WsRequestType};

use crate::tests::showing_alpha;
use crate::State;

fn history(session: &str) -> Effect {
    Effect::ReadSessionPayload {
        session_id: session.into(),
        read: PayloadRead::History(1),
    }
}

fn older(session: &str) -> Effect {
    Effect::ReadSessionPayload {
        session_id: session.into(),
        read: PayloadRead::Older { count: 50 },
    }
}

fn err(code: &str, message: &str) -> WsError {
    WsError {
        code: code.into(),
        message: message.into(),
        details: None,
    }
}

fn payload_reads(s: &State) -> Vec<WsRequestType> {
    s.session.sync
        .sent
        .iter()
        .filter_map(|command| match command {
            Command::Call { kind, .. }
                if matches!(
                    kind,
                    WsRequestType::GetSessionPayload | WsRequestType::GetSessionPayloadBefore
                ) =>
            {
                Some(*kind)
            }
            _ => None,
        })
        .collect()
}

#[test]
fn a_missing_page_route_reads_the_full_transcript_once() {
    let mut s = showing_alpha();
    for (session, code, message) in [
        (
            "sess-old",
            "not_implemented",
            "`get_session_payload_before` is not implemented by this server",
        ),
        (
            "sess-view",
            "forbidden",
            "`get_session_payload_before` requires write capability; this connection is view-only",
        ),
        ("sess-unsup", "unsupported", "persisted history is unavailable"),
    ] {
        let before = payload_reads(&s);
        s.history_payload_read(older(session), true, Err(err(code, message)));
        let mut after = payload_reads(&s);
        assert_eq!(
            after.split_off(before.len()),
            vec![WsRequestType::GetSessionPayload],
            "{code} falls back to the full transcript"
        );
        assert!(!s.session.chat.acp.older_failed(session), "{code} has not failed yet");

        let before = payload_reads(&s);
        s.history_payload_read(
            older(session),
            false,
            Err(err("unsupported", "persisted history is unavailable")),
        );
        assert_eq!(payload_reads(&s), before, "{code} does not send the full read again");
        assert!(s.session.chat.acp.older_failed(session), "{code} keeps the failed full read");
    }
}

#[test]
fn a_failed_page_read_stays_an_error() {
    let mut s = showing_alpha();
    let before = payload_reads(&s);
    s.history_payload_read(
        older("sess-fail"),
        true,
        Err(err("unsupported", "failed to read session payload page")),
    );
    assert_eq!(payload_reads(&s), before);
    assert!(s.session.chat.acp.older_failed("sess-fail"));
}

#[test]
fn a_forbidden_reply_that_is_not_a_missing_route_stays_an_error() {
    let mut s = showing_alpha();
    let before = payload_reads(&s);
    s.history_payload_read(older("sess-deny"), true, Err(err("forbidden", "not allowed")));
    assert_eq!(payload_reads(&s), before);
    assert!(s.session.chat.acp.older_failed("sess-deny"));
}

/// `host-alpha` shown as a saved remote computer, whose chats are cached for offline reading.
fn showing_saved_alpha() -> State {
    let mut s = showing_alpha();
    s.host_switcher.is_local_supervised = false;
    let host = s
        .remote_hosts
        .upsert_host(
            &AuthHost {
                id: "host-alpha".into(),
                display_name: "Home Studio".into(),
                public_spki: "spki-alpha".into(),
                generation: 1,
            },
            &[Route {
                url: "https://alpha.example.com".into(),
                kind: RouteKind::Tunnel,
                source: RouteSource::Advertised,
            }],
            1_700_000_000_000,
        )
        .unwrap();
    s.session.remote_host = Some(host);
    s
}

#[test]
fn a_crew_chat_is_not_saved_for_offline_reading_when_listed_or_read() {
    let mut s = showing_saved_alpha();
    s.chats_listed(Ok(Some(json!([
        { "sessionId": "q1", "projectId": "__unassigned__", "kind": "quick", "title": "Notes", "lastActivityAt": 2 },
        { "sessionId": "ada", "kind": "crew", "title": "Ada", "lastActivityAt": 3 }
    ]))));
    let read = json!({
        "metadata": { "id": "ada", "title": "Ada", "kind": "quick", "lastActivityAt": 3 },
        "messages": [{ "id": "m1", "seq": 1, "role": "user", "content": "Hello" }]
    });
    s.history_payload_read(history("ada"), false, Ok(Some(read)));
    let saved: Vec<String> = s.offline_chats.list_host("host-alpha").into_iter().map(|c| c.chat_id).collect();
    assert_eq!(saved, ["q1"]);
}

#[test]
fn paginated_history_page_never_overwrites_cached_full_transcript() {
    let mut s = showing_saved_alpha();

    let full_payload = json!({
        "metadata": {
            "id": "sess-paged",
            "title": "Long Session",
            "lastActivityAt": 1_700_000_004_000u64,
            "messageCount": 4,
            "lastSeq": 4
        },
        "messages": [
            { "id": "m1", "seq": 1, "role": "user", "content": "Turn 1 question" },
            { "id": "m2", "seq": 2, "role": "assistant", "content": "Turn 1 answer" },
            { "id": "m3", "seq": 3, "role": "user", "content": "Turn 2 question" },
            { "id": "m4", "seq": 4, "role": "assistant", "content": "Turn 2 answer" }
        ]
    });
    s.history_payload_read(history("sess-paged"), false, Ok(Some(full_payload.clone())));

    let expected_messages = vec![
        CachedChatMessage {
            role: CachedMessageRole::User,
            content: "Turn 1 question".into(),
        },
        CachedChatMessage {
            role: CachedMessageRole::Assistant,
            content: "Turn 1 answer".into(),
        },
        CachedChatMessage {
            role: CachedMessageRole::User,
            content: "Turn 2 question".into(),
        },
        CachedChatMessage {
            role: CachedMessageRole::Assistant,
            content: "Turn 2 answer".into(),
        },
    ];
    let cached = s
        .offline_chats
        .get_chat("host-alpha", "sess-paged")
        .expect("full transcript must be cached");
    assert_eq!(cached.title, "Long Session");
    assert_eq!(cached.messages, expected_messages);

    // Receiving page 2 (`get_session_payload_before`, `page == true`) with only the older slice
    // must never shrink or overwrite the cached full transcript.
    let page2_payload = json!({
        "metadata": {
            "id": "sess-paged",
            "title": "Long Session",
            "lastActivityAt": 1_700_000_002_000u64,
            "messageCount": 2,
            "lastSeq": 2
        },
        "messages": [
            { "id": "m1", "seq": 1, "role": "user", "content": "Turn 1 question" },
            { "id": "m2", "seq": 2, "role": "assistant", "content": "Turn 1 answer" }
        ],
        "exhausted": false
    });
    s.history_payload_read(older("sess-paged"), true, Ok(Some(page2_payload.clone())));

    // Even a `page == true` reply without an `exhausted` flag must never overwrite the cache.
    let page2_without_flag = json!({
        "metadata": { "id": "sess-paged", "title": "Truncated Page" },
        "messages": [
            { "id": "m1", "seq": 1, "role": "user", "content": "Only older message" }
        ]
    });
    s.history_payload_read(older("sess-paged"), true, Ok(Some(page2_without_flag)));

    // Direct defense-in-depth check on `cache_session_payload` for a paginated slice.
    s.cache_session_payload("sess-paged", &page2_payload);

    let after_page = s
        .offline_chats
        .get_chat("host-alpha", "sess-paged")
        .expect("cached full transcript must remain intact");
    assert_eq!(after_page.title, "Long Session");
    assert_eq!(after_page.messages, expected_messages);
    assert_eq!(after_page.preview, "Turn 2 answer");

    // A paginated reply for an uncached chat must not create a partial offline entry.
    s.history_payload_read(older("sess-unseen"), true, Ok(Some(page2_payload)));
    assert_eq!(s.offline_chats.get_chat("host-alpha", "sess-unseen"), None);

    // An explicit full-transcript fallback (`page == false`) after a missing page route DOES cache.
    s.history_payload_read(older("sess-fallback"), false, Ok(Some(full_payload)));
    let fallback_cached = s
        .offline_chats
        .get_chat("host-alpha", "sess-fallback")
        .expect("full fallback read must cache the complete transcript");
    assert_eq!(fallback_cached.messages, expected_messages);
}

#[test]
fn host_owner_lookup_is_an_unledgered_read_for_viewers_too() {
    // list_agents is a read permitted by the host's view-only capability gate.
    let mut s = showing_alpha();
    s.session.sync.sent.clear();
    assert!(s.run_agent_command(Effect::ListHostAgents { open: 1 }).is_none());
    assert!(matches!(s.session.sync.sent.as_slice(), [Command::Call {
        kind: WsRequestType::ListAgents, payload, ledgered: false, ..
    }] if payload == &json!({})));
}
