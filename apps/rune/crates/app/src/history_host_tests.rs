//! A missing older-page route reads the full transcript once. A failed full
//! read stays an error. A failed page read stays an error too.

use std::sync::Arc;

use client::ws::Command;
use model::acp::window::PayloadRead;
use model::acp::Effect;
use model::remote_cache::{CachedChatMessage, CachedMessageRole, OfflineChatCache};
use serde_json::json;
use troupe_protocol::ws::{AuthHost, Route, RouteKind, RouteSource, WsError, WsRequestType};

use crate::offline_chat_cache::{ChatCacheStore, NativeChatCacheStore};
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
fn a_crew_chat_read_before_the_first_list_is_not_saved_for_offline_reading() {
    let mut s = showing_saved_alpha();
    let mut read = json!({
        "metadata": { "id": "ada", "title": "Ada", "kind": "quick", "lastActivityAt": 3 },
        "messages": [{ "id": "m1", "seq": 1, "role": "user", "content": "Hello" }]
    });
    let saved = |s: &State| s.offline_chats.list_host("host-alpha").len();
    s.history_payload_read(history("ada"), false, Ok(Some(read.clone())));
    assert_eq!(saved(&s), 1, "an older host does not say whose chat it is");

    // The start of an open may be only a page. It says so too.
    read["metadata"]["crew"] = json!(true);
    read["exhausted"] = json!(false);
    s.history_payload_read(history("ada"), false, Ok(Some(read.clone())));
    assert_eq!(saved(&s), 0);

    // The list knows better: the member was let go since.
    s.chats_listed(Ok(Some(json!([
        { "sessionId": "ada", "projectId": "__unassigned__", "kind": "quick", "title": "Ada", "lastActivityAt": 3 }
    ]))));
    s.history_payload_read(history("ada"), false, Ok(Some(read)));
    assert_eq!(saved(&s), 1);
}

/// An older host lists a member's chat as quick. The host that knows better finds it saved.
#[test]
fn a_chat_that_turns_out_to_be_a_members_leaves_every_offline_copy() {
    let dir = std::env::temp_dir().join(format!("troupe-rune-crew-offline-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    crate::remote_hosts::override_test_file(Some(dir.join("remote").join("client.json")));
    let snapshots = Arc::new(NativeChatCacheStore::for_dir(dir.join("chat-cache")));
    let mut s = showing_saved_alpha();
    s.push.chat_cache = snapshots.clone();
    let ada = json!({
        "id": "ada", "agentId": "claude", "status": "active", "title": "Ada",
        "activeTurn": false, "openTurnId": null, "projectId": "__unassigned__"
    });
    s.session.chat.acp.sessions.insert("ada".into(), serde_json::from_value(ada).unwrap());
    let list = |s: &mut State, kind: &str| {
        s.chats_listed(Ok(Some(json!([
            { "sessionId": "q1", "projectId": "__unassigned__", "kind": "quick", "title": "Notes", "lastActivityAt": 2 },
            { "sessionId": "ada", "projectId": "__unassigned__", "kind": kind, "title": "Ada", "lastActivityAt": 3 },
            { "sessionId": "ben", "projectId": "__unassigned__", "kind": kind, "title": "Ben", "lastActivityAt": 4 }
        ]))));
        s.persist_offline_cached_chat("ada");
        let ids = |cache: &OfflineChatCache| -> Vec<String> {
            cache.list_host("host-alpha").into_iter().map(|c| c.chat_id).collect()
        };
        let disk = ids(&crate::remote_hosts::load_offline_chats());
        (ids(&s.offline_chats), disk, snapshots.get_json("host-alpha", "ada").is_some())
    };
    let as_quick = list(&mut s, "quick");
    // A folder in the place of the file refuses the save. The next list tries again.
    let (file, aside) = (dir.join("remote").join("offline-chats.json"), dir.join("aside.json"));
    std::fs::rename(&file, &aside).unwrap();
    std::fs::create_dir(&file).unwrap();
    list(&mut s, "crew");
    std::fs::remove_dir(&file).unwrap();
    std::fs::rename(&aside, &file).unwrap();
    let as_crew = list(&mut s, "crew");
    crate::remote_hosts::override_test_file(None);
    let _ = std::fs::remove_dir_all(&dir);
    let all = vec!["ben".to_owned(), "ada".to_owned(), "q1".to_owned()];
    let quick_only = vec!["q1".to_owned()];
    assert_eq!(as_quick, (all.clone(), all, true));
    assert_eq!(as_crew, (quick_only.clone(), quick_only, false));
}

/// The file is replaced, not written in place, so one that cannot be read could still be lost.
#[cfg(unix)]
#[test]
fn a_file_of_offline_chats_that_cannot_be_read_now_keeps_its_chats() {
    use std::os::unix::fs::PermissionsExt;
    let dir = std::env::temp_dir().join(format!("troupe-rune-offline-unread-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    crate::remote_hosts::override_test_file(Some(dir.join("remote").join("client.json")));
    let file = dir.join("remote").join("offline-chats.json");
    let mut s = showing_saved_alpha();
    let mut list = |id: &str| {
        s.chats_listed(Ok(Some(json!([
            { "sessionId": id, "projectId": "__unassigned__", "kind": "quick", "title": "Notes", "lastActivityAt": 2 }
        ]))));
    };
    let saved = || -> Vec<String> {
        let disk = crate::remote_hosts::load_offline_chats();
        disk.list_host("host-alpha").into_iter().map(|c| c.chat_id).collect()
    };
    let mode = |mode| std::fs::set_permissions(&file, std::fs::Permissions::from_mode(mode)).unwrap();
    list("q1");
    mode(0o000);
    list("q2");
    mode(0o600);
    let after_unread = saved();
    // Nothing can be read from this one any more, so it does not stop later saves.
    std::fs::write(&file, "{").unwrap();
    list("q3");
    let after_broken = saved();
    crate::remote_hosts::override_test_file(None);
    let _ = std::fs::remove_dir_all(&dir);
    assert!(after_unread.contains(&"q1".to_owned()), "{after_unread:?}");
    assert_eq!(after_broken, ["q3"]);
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
    s.cache_session_payload("sess-paged", &page2_payload, false);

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
    assert!(s.run_history_effect(Effect::ListHostAgents { open: 1 }).is_none());
    assert!(matches!(s.session.sync.sent.as_slice(), [Command::Call {
        kind: WsRequestType::ListAgents, payload, ledgered: false, ..
    }] if payload == &json!({})));
}

/// The host has what happened while a chat was closed; a copy kept here would not. Every open reads the host, also when
/// this client read the same chat a moment ago.
#[test]
fn every_open_of_a_chat_reads_the_host_again() {
    let mut s = crate::tests::loaded();
    let tails = |s: &State| {
        s.session.sync
            .sent
            .iter()
            .filter_map(|c| match c {
                Command::Call { call, kind: WsRequestType::GetSessionPayloadTail, .. } => Some(*call),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let shown = |s: &State| s.session.chat.acp.messages["chat-1"].iter().map(|m| m.id.clone()).collect::<Vec<_>>();
    let mut history = Vec::new();
    for open in 1..=2 {
        s.reopen_chat_on_new_agent("chat-1");
        s.flush_chat();
        assert_eq!(tails(&s).len(), open, "open {open} asks the host");
        history.push(json!({ "id": format!("m{open}"), "role": "user", "seq": open, "timestamp": open, "streaming": false,
            "blocks": [{ "type": "text", "text": "hi" }] }));
        let payload = json!({ "metadata": { "id": "chat-1", "agentId": "agent-1", "title": "Chat", "status": "closed", "lastSeq": open },
            "messages": history, "toolCalls": [], "switches": [] });
        let call = *tails(&s).last().expect("the read");
        s.apply(client::ws::Output::Reply { call, result: Ok(Some(payload)) });
        for _ in 0..4 {
            s.flush_chat();
        }
        assert_eq!(shown(&s).len(), open, "open {open} shows what the host has now: {:?}", shown(&s));
        assert!(!s.session.chat.acp.history_opening("chat-1"), "open {open} is over");
    }
}
