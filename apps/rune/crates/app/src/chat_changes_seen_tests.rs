use client::ws::{Command, Output};
use serde_json::{Value, json};
use troupe_protocol::ws::{WsError, WsRequestType};

use crate::State;
use crate::chat_changes_seen::{MAX_SEEN_SESSIONS, SEEN_KEY, Seen};
use crate::tests::{connected, read_reply};

fn failure(code: &str) -> WsError {
    WsError { code: code.into(), message: String::new(), details: None }
}

fn writes(s: &State) -> Vec<Value> {
    calls(s).into_iter().filter(|(_, kind, _)| *kind == WsRequestType::StoreWrite).map(|(_, _, payload)| payload["value"]["data"].clone()).collect()
}

fn fail_last_write(s: &mut State, code: &str) {
    let call = calls(s).into_iter().rfind(|(_, kind, _)| *kind == WsRequestType::StoreWrite).expect("a write").0;
    s.apply(Output::Reply { call, result: Err(failure(code)) });
}

/// The `changes-seen` store calls sent so far: call id, kind and payload.
fn calls(s: &State) -> Vec<(u64, WsRequestType, Value)> {
    s.session.sync
        .sent
        .iter()
        .filter_map(|command| match command {
            Command::Call { call, kind, payload, .. } if payload["key"].as_str().is_some_and(|k| k.ends_with(&format!("/{SEEN_KEY}"))) => Some((*call, *kind, payload.clone())),
            _ => None,
        })
        .collect()
}

#[test]
fn a_mark_moves_its_chat_to_the_newest_place() {
    let mut seen = Seen::default();
    assert!(seen.mark("a", "1"));
    assert!(seen.mark("b", "1"));
    assert!(!seen.mark("b", "1"), "the same fingerprint on the newest chat changes nothing");
    assert!(seen.mark("a", "1"), "the same fingerprint on an older chat moves it up");
    assert_eq!(seen.to_value()["order"], json!(["b", "a"]));
    assert!(seen.mark("a", "2"));
    assert!(seen.is_seen("a", "2"));
    assert!(!seen.is_seen("a", "1"));
}

#[test]
fn the_seen_record_keeps_the_newest_200_chats() {
    let mut seen = Seen::default();
    for i in 0..MAX_SEEN_SESSIONS + 5 {
        seen.mark(&format!("chat-{i}"), "f");
    }
    assert_eq!(seen.len(), MAX_SEEN_SESSIONS);
    assert_eq!(seen.get("chat-0"), None, "the chat seen longest ago dropped first");
    assert_eq!(seen.get("chat-4"), None);
    assert!(seen.is_seen("chat-5", "f"));
    assert_eq!(seen.to_value()["seen"].as_object().map(|m| m.len()), Some(MAX_SEEN_SESSIONS));
    seen.mark("chat-5", "g");
    seen.mark("fresh", "f");
    assert_eq!(seen.get("chat-6"), None, "a re-marked chat is kept, the next oldest goes");
    assert!(seen.is_seen("chat-5", "g"));
}

#[test]
fn a_stored_record_loads_in_its_order_under_this_runs_marks() {
    let mut seen = Seen::default();
    seen.mark("c", "new");
    seen.load(&json!({ "seen": { "a": "1", "b": "2", "c": "old", "d": "4" }, "order": ["b", "a", "c"] }));
    assert!(seen.is_seen("c", "new"), "this run's mark is fresher");
    assert!(seen.is_seen("d", "4"), "an id missing from the order is kept");
    assert_eq!(seen.to_value()["order"], json!(["b", "a", "d", "c"]));
}

#[test]
fn an_unreadable_stored_record_is_ignored() {
    for bad in [json!(null), json!("x"), json!({ "seen": 4 }), json!({ "order": ["a"] })] {
        let mut seen = Seen::default();
        seen.mark("a", "1");
        seen.load(&bad);
        assert!(seen.is_seen("a", "1") && seen.len() == 1, "{bad}");
    }
    let mut seen = Seen::default();
    seen.load(&json!({ "seen": { "a": 1, "b": "2" }, "order": ["a", "b", 7] }));
    assert_eq!(seen.len(), 1, "a non-text fingerprint is dropped");
    assert!(seen.is_seen("b", "2"));
}

#[test]
fn the_saved_record_is_read_once_and_restores_the_dots() {
    let mut s = connected();
    s.read_changes_seen();
    s.read_changes_seen();
    let sent = calls(&s);
    assert_eq!(sent.len(), 1, "one read");
    assert_eq!(sent[0].1, WsRequestType::StoreRead);
    s.apply(read_reply(sent[0].0, json!({ "_version": 1, "data": { "seen": { "chat-1": "fp" }, "order": ["chat-1"] } })));
    assert!(s.session.chat.changes.seen.is_seen("chat-1", "fp"));
    s.read_changes_seen();
    assert_eq!(calls(&s).len(), 1, "never read again");
}

#[test]
fn a_mark_is_written_with_the_whole_record_once_the_read_landed() {
    let mut s = connected();
    s.read_changes_seen();
    let (call, _, _) = calls(&s)[0].clone();
    s.mark_seen_files("chat-2", "fp2");
    assert_eq!(calls(&s).len(), 1, "no write before the saved record is read: it would replace it");
    s.apply(read_reply(call, json!({ "_version": 1, "data": { "seen": { "chat-1": "fp" }, "order": ["chat-1"] } })));
    let writes: Vec<_> = calls(&s).into_iter().filter(|(_, kind, _)| *kind == WsRequestType::StoreWrite).collect();
    assert_eq!(writes.len(), 1, "the early mark is written once the read lands");
    let data = &writes[0].2["value"]["data"];
    assert_eq!(data["order"], json!(["chat-1", "chat-2"]));
    assert_eq!(data["seen"]["chat-2"].as_str().map(str::len), Some(16), "a digest is stored, not the fingerprint");
    assert!(s.session.chat.changes.seen.is_seen("chat-1", "fp"), "an older record's raw fingerprint is digested on load");
    s.mark_seen_files("chat-2", "fp2");
    assert_eq!(calls(&s).len(), 2, "an unchanged mark writes nothing");
    s.mark_seen_files("chat-3", "fp3");
    assert_eq!(calls(&s).len(), 3);
}

#[test]
fn a_read_lost_to_a_closed_link_is_asked_again() {
    let mut s = connected();
    s.read_changes_seen();
    s.changes_seen_unread("closed");
    s.read_changes_seen();
    assert_eq!(calls(&s).len(), 2, "asked again after the link dropped");
}

#[test]
fn an_unknown_read_failure_keeps_writes_blocked_and_asks_again_on_the_next_mark_or_link() {
    let mut s = connected();
    s.read_changes_seen();
    s.changes_seen_unread("boom");
    for _ in 0..3 {
        s.read_changes_seen();
    }
    assert_eq!(calls(&s).len(), 1, "no retry loop");
    s.mark_seen_files("chat-1", "fp");
    let sent = calls(&s);
    assert_eq!(sent.len(), 2, "the mark asks for the record again, without writing over it");
    assert_eq!(sent[1].1, WsRequestType::StoreRead);
    s.mark_seen_files("chat-1", "fp");
    assert_eq!(calls(&s).len(), 2, "an unchanged mark asks nothing");
    s.apply(read_reply(sent[1].0, json!({ "_version": 1, "data": { "seen": { "chat-0": "x" }, "order": ["chat-0"] } })));
    assert_eq!(writes(&s).len(), 1, "written once the record is read");
    assert_eq!(writes(&s)[0]["order"], json!(["chat-0", "chat-1"]), "the stored chats are kept");

    // A new link asks again with nothing marked; a missing record is a read at revision 0.
    let mut s = connected();
    s.read_changes_seen();
    s.changes_seen_unread("boom");
    relive(&mut s);
    s.read_changes_seen();
    let sent = calls(&s);
    assert_eq!(sent.len(), 2, "the next link asks again");
    s.apply(read_reply(sent[1].0, Value::Null));
    s.mark_seen_files("chat-1", "fp");
    assert_eq!(writes(&s).len(), 1, "a missing record initializes normally");
}

#[test]
fn a_failed_write_goes_again_on_the_next_link_until_it_is_acknowledged() {
    let mut s = connected();
    s.read_changes_seen();
    s.apply(read_reply(calls(&s)[0].0, Value::Null));
    s.mark_seen_files("chat-1", "fp");
    assert_eq!(writes(&s).len(), 1);
    fail_last_write(&mut s, "closed");
    s.mark_seen_files("chat-1", "fp");
    assert_eq!(writes(&s).len(), 1, "an unchanged mark does not resend on every frame");
    relive(&mut s);
    assert_eq!(writes(&s).len(), 2, "the latest record is sent again on the next link");
    assert_eq!(writes(&s)[1], writes(&s)[0]);
    fail_last_write(&mut s, "STORE_WRITE_FAILED");
    relive(&mut s);
    assert_eq!(writes(&s).len(), 3, "and again while it keeps failing");
    let call = calls(&s).into_iter().rfind(|(_, kind, _)| *kind == WsRequestType::StoreWrite).expect("a write").0;
    s.apply(Output::Reply { call, result: Ok(None) });
    relive(&mut s);
    assert_eq!(writes(&s).len(), 3, "an acknowledged write is not sent again");
}

#[test]
fn a_changed_mark_after_a_failed_write_sends_the_whole_latest_record() {
    let mut s = connected();
    s.read_changes_seen();
    s.apply(read_reply(calls(&s)[0].0, Value::Null));
    s.mark_seen_files("chat-1", "fp");
    fail_last_write(&mut s, "boom");
    s.mark_seen_files("chat-2", "fp2");
    assert_eq!(writes(&s).len(), 2);
    assert_eq!(writes(&s)[1]["order"], json!(["chat-1", "chat-2"]));
}

#[test]
fn marks_made_before_the_read_that_fail_to_write_are_not_lost() {
    let mut s = connected();
    s.read_changes_seen();
    s.mark_seen_files("chat-1", "fp");
    s.apply(read_reply(calls(&s)[0].0, Value::Null));
    assert_eq!(writes(&s).len(), 1);
    fail_last_write(&mut s, "closed");
    relive(&mut s);
    assert_eq!(writes(&s).len(), 2);
}

#[test]
fn the_record_stays_small_with_long_paths_and_old_long_records_load() {
    let long = format!("{}:1:0:modified", "very/long/path/".repeat(40));
    let mut seen = Seen::default();
    for i in 0..MAX_SEEN_SESSIONS {
        seen.mark(&format!("chat-{i}"), &format!("{long}{i}\n{long}"));
    }
    let bytes = serde_json::to_vec(&seen.to_value()).map_or(usize::MAX, |v| v.len());
    assert!(bytes < 64 * 1024, "{bytes} bytes for 200 chats");
    assert!(seen.is_seen("chat-7", &format!("{long}7\n{long}")));
    assert!(!seen.is_seen("chat-7", &long));

    let mut old = Seen::default();
    old.load(&json!({ "seen": { "a": long, "b": "0123456789abcdef" }, "order": ["a", "b"] }));
    assert!(old.is_seen("a", &long), "a whole fingerprint is compared by its digest");
    assert_eq!(old.get("b"), Some("0123456789abcdef"), "a digest loads as it is");
    let resaved = old.to_value();
    let mut again = Seen::default();
    again.load(&resaved);
    assert!(again.is_seen("a", &long), "loading a digest twice changes nothing");
}

#[test]
fn switching_hosts_starts_the_seen_record_over() {
    let mut s = connected();
    s.read_changes_seen();
    let first = calls(&s)[0].0;
    s.mark_seen_files("chat-a", "fp");
    s.reset_for_host_switch();
    relive(&mut s);
    assert!(s.session.chat.changes.seen.is_empty(), "host A's marks are not host B's");
    s.apply(read_reply(first, json!({ "_version": 1, "data": { "seen": { "chat-x": "fp" }, "order": ["chat-x"] } })));
    assert!(s.session.chat.changes.seen.is_empty(), "a reply to host A's read is dropped");
    s.read_changes_seen();
    let sent = calls(&s);
    assert_eq!(sent.len(), 1, "host B's record is asked for (the switch cleared host A's calls), not left Asked forever");
    s.mark_seen_files("chat-b", "fp");
    assert!(writes(&s).is_empty(), "no write before host B's record is read");
    s.apply(read_reply(sent[0].0, json!({ "_version": 1, "data": { "seen": { "chat-y": "fp" }, "order": ["chat-y"] } })));
    assert_eq!(writes(&s).len(), 1);
    assert_eq!(writes(&s)[0]["order"], json!(["chat-y", "chat-b"]), "host B's record is kept, host A's mark is not in it");
}

#[test]
fn a_new_link_to_the_same_host_keeps_what_was_seen() {
    let mut s = connected();
    s.read_changes_seen();
    s.apply(read_reply(calls(&s)[0].0, Value::Null));
    s.mark_seen_files("chat-a", "fp");
    relive(&mut s);
    s.read_changes_seen();
    assert!(s.session.chat.changes.seen.is_seen("chat-a", "fp"));
    assert_eq!(calls(&s).iter().filter(|(_, kind, _)| *kind == WsRequestType::StoreRead).count(), 1, "the record is not read again");
}

/// The link drops and comes back on its own (`Status::Live` after a reconnect).
fn relive(s: &mut crate::State) {
    s.session.status = client::link::Status::Reconnecting { tries: 1, delay_s: 1.0 };
    s.apply(Output::Status(client::link::Status::Live));
}

#[test]
fn the_record_is_not_read_while_the_host_is_offline() {
    let mut s = connected();
    s.session.status = client::link::Status::HostOffline;
    s.read_changes_seen();
    assert!(calls(&s).is_empty(), "no read is queued while the host is offline");
    s.apply(Output::Status(client::link::Status::Live));
    s.read_changes_seen();
    assert_eq!(calls(&s).len(), 1, "the live link reads it");
}
