use serde_json::json;

use super::*;

/// The records of a chat, one after the other.
fn records(events: &[(&str, Value)]) -> Vec<PersistedEventRecord> {
    let record = |(at, (type_, payload)): (usize, &(&str, Value))| {
        serde_json::from_value(json!({
            "schemaVersion": 1, "sessionId": "chat", "seq": at + 1, "type": type_,
            "recordedAt": 1, "payload": payload
        }))
        .unwrap()
    };
    events.iter().enumerate().map(record).collect()
}

fn prompt(turn: &str) -> (&'static str, Value) {
    ("user_prompt", json!({ "turnId": turn }))
}

fn end(turn: &str, stop: &str) -> (&'static str, Value) {
    let payload = json!({ "turnId": turn, "stopReason": stop });
    ("prompt_complete", payload)
}

/// The host closed in order while `turn` ran.
fn closed(turn: &str) -> (&'static str, Value) {
    let payload = json!({ "turnId": turn, "stopReason": "interrupted", "atClose": true });
    ("prompt_complete", payload)
}

fn tool(title: &str, kind: &str) -> (&'static str, Value) {
    let call = json!({ "toolCallId": title, "title": title, "kind": kind });
    ("tool_call", json!({ "toolCall": call }))
}

fn how(events: &[(&str, Value)], asked: &[Asked]) -> TurnEnd {
    left(&records(events), asked).unwrap().unwrap().how
}

fn cut_off(may_have_acted: bool) -> TurnEnd {
    TurnEnd::CutOff { may_have_acted }
}

#[test]
fn only_what_is_known_to_read_changed_nothing() {
    let after = |step| how(&[prompt("one"), step, closed("one")], &[]);
    for (title, kind) in [
        ("Read a.txt", "read"),
        ("Search", "search"),
        ("ToolSearch", "other"),
        ("mcp__troupe__crew_until_done", "other"),
        ("troupe.crew_look_back", "other"),
        ("mcp__troupe__crew_projects", "other"),
    ] {
        assert_eq!(after(tool(title, kind)), cut_off(false), "{title}");
    }
    for (title, kind) in [
        ("ls", "execute"),
        ("https://x", "fetch"),
        ("Edit a.txt", "edit"),
        ("mcp__mail__crew_until_done", "other"),
        ("mcp__troupe__crew_hand_off", "other"),
        ("crew_until_done", "execute"),
    ] {
        assert_eq!(after(tool(title, kind)), cut_off(true), "{title}");
    }
    let plan = json!({ "toolCall": { "toolCallId": "p", "kind": "think", "planTool": true } });
    assert_eq!(after(("tool_call", plan)), cut_off(false));
    let mut notice = tool("Nearly at the limit", "other");
    notice.1["toolCall"]["toolCallId"] = json!("troupe-trace:warning:1");
    assert_eq!(after(notice), cut_off(false), "no tool ran");
    let helper = json!({ "toolCall": {
        "toolCallId": "h", "kind": "read", "_meta": { SUBAGENT_META_KEY: { "activity": "idle" } }
    }});
    assert_eq!(after(("tool_call", helper)), cut_off(true));
}

#[test]
fn a_step_that_was_refused_or_not_answered_did_not_run() {
    let asked = |call: &str, was_let| Asked {
        turn: Some("one".to_string()),
        call: call.to_string(),
        was_let,
    };
    let events = [prompt("one"), tool("send", "execute"), closed("one")];
    assert_eq!(how(&events, &[asked("send", false)]), cut_off(false));
    assert_eq!(how(&events, &[asked("send", true)]), cut_off(true));
    // One that the chat kept nothing of.
    let events = [prompt("one"), closed("one")];
    assert_eq!(how(&events, &[asked("send", true)]), cut_off(true));
    let earlier = Asked {
        turn: Some("zero".to_string()),
        ..asked("send", true)
    };
    assert_eq!(how(&events, &[earlier]), cut_off(false));
}

#[test]
fn a_turn_that_ended_before_the_host_did_ended() {
    let ended = |stop| {
        how(
            &[prompt("one"), tool("ls", "execute"), end("one", stop)],
            &[],
        )
    };
    assert_eq!(ended("end_turn"), TurnEnd::Finished);
    assert_eq!(ended("cancelled"), TurnEnd::Stopped);
    // The computer may have ended the agent first.
    assert_eq!(ended("crashed"), cut_off(true));
}

#[test]
fn a_turn_that_the_chat_went_on_with_is_the_newest_until_another_begins() {
    let mut events = vec![
        prompt("one"),
        tool("ls", "execute"),
        end("one", "cancelled"),
        prompt("claude-limit-1"),
    ];
    let found = left(&records(&events), &[]).unwrap().unwrap();
    assert_eq!((found.root.as_str(), found.how), ("one", cut_off(true)));
    assert!(found.was_running);

    events.push(end("claude-limit-1", "end_turn"));
    events.push(prompt("two"));
    let found = left(&records(&events), &[]).unwrap().unwrap();
    assert_eq!((found.root.as_str(), found.how), ("two", cut_off(true)));
}

/// A step that it saved last may be missing then.
#[test]
fn a_turn_in_which_the_host_was_killed_may_have_acted() {
    let read = tool("Read a.txt", "read");
    let events = [prompt("one"), read, closed("one")];
    assert_eq!(how(&events, &[]), cut_off(false));
    // Written by a later start, or by a host that did not say which.
    let mut swept = end("one", "interrupted");
    for says in [None, Some(false)] {
        if let Some(at_close) = says {
            swept.1["atClose"] = json!(at_close);
        }
        let events = [events[0].clone(), events[1].clone(), swept.clone()];
        assert_eq!(how(&events, &[]), cut_off(true), "{says:?}");
    }
    assert_eq!(how(&events[..2], &[]), cut_off(true), "it has no end");
    let events = [prompt("one"), end("one", "end_turn")];
    assert_eq!(how(&events, &[]), TurnEnd::Finished);
}

#[test]
fn what_nobody_can_tell_is_no_answer() {
    assert_eq!(left(&[], &[]), Ok(None));
    let nameless = ("user_prompt", json!({}));
    assert!(left(&records(&[nameless]), &[]).is_err());
    assert!(left(&records(&[prompt("claude-limit-1")]), &[]).is_err());
}

/// Troupe ended it itself, so no computer went down in it.
#[test]
fn a_turn_that_went_in_circles_was_not_cut_off() {
    let mut stopped = end("one", "error");
    let why = json!({ "message": "x", "providerCode": "went_in_circles", "times": 10 });
    stopped.1["error"] = why;
    let events = [prompt("one"), tool("ls", "execute"), stopped];
    assert_eq!(how(&events, &[]), TurnEnd::InCircles(10));
    let mut failed = events;
    failed[2].1["error"]["providerCode"] = json!("provider_request_rejected");
    assert_eq!(how(&failed, &[]), cut_off(true));
}
