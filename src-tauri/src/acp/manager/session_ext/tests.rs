use serde_json::json;

use super::turns::*;
use super::*;
use crate::acp::session_persistence::{PersistedEventRecord, SESSION_SCHEMA_VERSION};

fn text(t: &str) -> Value {
    json!({ "type": "text", "text": t })
}

fn record(seq: u64, kind: &str, payload: Value) -> PersistedEventRecord {
    PersistedEventRecord {
        schema_version: SESSION_SCHEMA_VERSION,
        session_id: "s".into(),
        seq,
        type_: kind.into(),
        recorded_at: seq,
        payload,
    }
}

/// `(prompt, reply, reply id)` per turn.
fn saved(turns: &[(&str, &str, &str)]) -> Vec<PersistedEventRecord> {
    let mut out = Vec::new();
    for (i, (prompt, reply, id)) in turns.iter().enumerate() {
        let seq = i as u64 * 2 + 1;
        out.push(record(
            seq,
            "user_prompt",
            json!({ "turnId": format!("t{i}"), "content": [text(prompt)] }),
        ));
        if !reply.is_empty() {
            out.push(record(
                seq + 1,
                "message_chunk",
                json!({ "role": "agent", "messageId": id, "content": text(reply) }),
            ));
        }
    }
    out
}

fn replayed(turns: &[(&str, &str, &str)]) -> Vec<ReplayedTurn> {
    let mut out = vec![json!({ "sessionUpdate": "session_info_update", "title": "x" })];
    for (i, (prompt, reply, id)) in turns.iter().enumerate() {
        let user = format!("u{i}");
        out.push(json!({ "sessionUpdate": "user_message_chunk", "messageId": user, "content": text(prompt) }));
        if i > 0 {
            out.push(
                json!({ "sessionUpdate": "cursor_update", "cursorId": format!("before:{i}"),
                "capabilities": { "fork": {} },
                "anchor": { "type": "user_message", "messageId": user, "position": "before" } }),
            );
        }
        if !reply.is_empty() {
            out.push(json!({ "sessionUpdate": "agent_message_chunk", "messageId": id, "content": text(reply) }));
        }
    }
    replayed_turns(&out)
}

fn cut(s: &[(&str, &str, &str)], at: usize, r: &[(&str, &str, &str)]) -> Result<Cut, &'static str> {
    let s = saved_turns(&saved(s));
    assert_eq!(find_saved(&s, &format!("turn:t{at}")), Some(at));
    cut_after(&s, at, &replayed(r))
}

fn before(i: usize) -> Result<Cut, &'static str> {
    Ok(Cut::At(format!("before:{i}")))
}

#[test]
fn local_commands_are_told_from_real_turns() {
    let kind = |t: &str| prompt_kind(&[text(t)]);
    for local in [
        "/status",
        " /Skills ",
        "/mcp",
        "/plan",
        "/goal",
        "/goal clear",
        "/review-branch",
    ] {
        assert_eq!(kind(local), PromptKind::Local, "{local}");
    }
    for command in ["/compact", "/review", "/goal ship it", "/review-commit abc"] {
        assert_eq!(kind(command), PromptKind::Command, "{command}");
    }
    for prompt in ["hello", "/unknown", "/", "/$skill"] {
        assert_eq!(kind(prompt), PromptKind::Prompt, "{prompt}");
    }
    assert!(has_no_real_turn(&[]));
    assert!(has_no_real_turn(&saved(&[
        ("/status", "ok", ""),
        ("/plan", "", "")
    ])));
    assert!(!has_no_real_turn(&saved(&[
        ("/status", "ok", ""),
        ("hi", "", "")
    ])));
    assert!(!has_no_real_turn(&[record(1, "tool_call", json!({}))]));
    let startup = json!({ "toolCall": { "toolCallId": "mcp_startup.troupe.1" } });
    assert!(has_no_real_turn(&[record(1, "tool_call", startup)]));
}

#[test]
fn a_cut_keeps_the_picked_turn() {
    let turns = [("one", "1", "a"), ("two", "2", "b"), ("three", "3", "c")];
    assert_eq!(cut(&turns, 0, &turns), before(1));
    assert_eq!(cut(&turns, 1, &turns), before(2));
    assert_eq!(cut(&turns, 2, &turns), Ok(Cut::Whole));
}

#[test]
fn a_cut_skips_what_codex_did_not_store() {
    let s = [
        ("one", "1", "a"),
        ("/status", "st", ""),
        ("lost", "", ""),
        ("two", "2", "b"),
        ("/mcp", "m", ""),
    ];
    let r = [("one", "1", "a"), ("two", "2", "b")];
    assert_eq!(cut(&s, 0, &r), before(1));
    assert_eq!(cut(&s, 1, &r), before(1));
    assert_eq!(cut(&s, 2, &r), before(1));
    assert_eq!(cut(&s, 3, &r), Ok(Cut::Whole));
}

#[test]
fn turns_without_ids_match_by_text_then_by_place() {
    let s = [("one", "1", ""), ("same", "x", ""), ("same", "x", "")];
    assert_eq!(cut(&s, 1, &s), before(2));
    let r = [("uno", "i", ""), ("dos", "ii", ""), ("tres", "iii", "")];
    assert_eq!(cut(&s, 0, &r), before(1));
    // Uneven and unlike: no guess.
    assert!(cut(&s, 1, &r[..2]).is_err());
}

#[test]
fn a_cut_before_everything_or_before_a_command_is_refused() {
    let s = [("/status", "st", ""), ("two", "2", "b")];
    assert!(cut(&s, 0, &s[1..]).is_err());
    let s = [("one", "1", "a"), ("/compact", "", ""), ("two", "2", "b")];
    assert!(cut(&s, 0, &[s[0], s[2]]).is_err());
    assert_eq!(cut(&s, 1, &[s[0], s[2]]), before(1));
}

fn init() -> Value {
    json!({
        "agentInfo": { "name": "@agentclientprotocol/codex-acp" },
        "agentCapabilities": { "sessionCapabilities": {
            "close": {}, "fork": {}, "options": {}, "_meta": { "ephemeral": {} } } },
        "_meta": { "sessionRead": { "supported": true } }
    })
}

#[test]
fn capabilities_come_from_the_raw_answer() {
    let caps = negotiated(&init(), true);
    assert!(caps.codex && caps.read && caps.options && caps.ephemeral && caps.fork && caps.cursors);
    assert!(!negotiated(&init(), false).cursors);
    let mut other = init();
    other["agentInfo"]["name"] = json!("claude-agent-acp");
    let caps = negotiated(&other, false);
    assert!(!caps.codex && !caps.fork && !caps.read && !caps.ephemeral);
}

#[test]
fn other_agents_keep_their_capabilities() {
    let state = Mutex::new(DriverState::new());
    let mut caps = AgentCapabilities::default();
    negotiate(&state, &mut caps, &json!({}));
    assert_eq!(caps, AgentCapabilities::default());
    let message = UntypedMessage::new("initialize", json!({ "clientCapabilities": {} })).unwrap();
    let sent = with_cursors(Ok(message), &state).unwrap();
    assert_eq!(sent.params, json!({ "clientCapabilities": {} }));
    let cursor = json!({ "sessionId": "s", "update": { "sessionUpdate": "cursor_update" } });
    assert!(!claim_update(&state, &cursor));
}

#[test]
fn only_a_declared_one_shot_is_throwaway() {
    let one_shot = SessionCreationContext {
        ephemeral: true,
        throwaway: true,
        ..Default::default()
    };
    assert!(is_throwaway(&one_shot));
    assert!(!is_throwaway(&SessionCreationContext {
        promotable: true,
        ..one_shot.clone()
    }));
    assert!(!is_throwaway(&SessionCreationContext {
        throwaway: false,
        ..one_shot.clone()
    }));
    assert!(!is_throwaway(&SessionCreationContext {
        ephemeral: false,
        ..one_shot.clone()
    }));
    let child = ChildOrigin {
        root_session_id: "r".into(),
        parent_session_id: "r".into(),
        parent_dispatch_id: None,
        dispatch_id: "d".into(),
        depth: 1,
        auto_approve: false,
        work: Default::default(),
    };
    assert!(!is_throwaway(&SessionCreationContext {
        child_origin: Some(child),
        ..one_shot
    }));
}

fn refusal(reason: &str) -> agent_client_protocol::Error {
    agent_client_protocol::Error::new(-32600, "Invalid request: why")
        .data(json!({ "reason": reason }))
}

#[test]
fn reasons_become_tags() {
    assert_eq!(
        reopen_error(refusal("thread_active_writer")),
        "ACP_THREAD_ACTIVE_WRITER: why"
    );
    assert_eq!(
        reopen_error(refusal("model_provider_mismatch")),
        "ACP_MODEL_PROVIDER_MISMATCH: why"
    );
    assert!(is_final_refusal(&reopen_error(refusal(
        "model_provider_not_configured"
    ))));
    let other = reopen_error(refusal("archived"));
    assert_eq!(other, acp_err_wire_string(refusal("archived")));
    assert!(!is_final_refusal(&other));
}

#[test]
fn a_bridged_pi_forks_and_keeps_its_imports() {
    let state = Mutex::new(DriverState::new());
    let mut caps = AgentCapabilities::default();
    negotiate(&state, &mut caps, &json!({ "_meta": { "troupe/pi": { "bridged": false } } }));
    assert_eq!(caps, AgentCapabilities::default());
    negotiate(&state, &mut caps, &json!({ "_meta": { "troupe/pi": { "bridged": true } } }));
    assert!(offered(&caps, "fork") && offered(&caps, "forkAtTurn") && offered(&caps, "ephemeral"));
    assert!(!offered(&caps, "read") && !offered(&caps, "codex"));
    assert!(caps.meta.unwrap().contains_key("troupe/fork"));
}

#[test]
fn a_pi_cut_skips_the_commands_pi_acp_serves() {
    let mut turns = saved_turns(&saved(&[
        ("first", "one", "a"),
        ("/session", "Session: s", "b"),
        ("/status", "two", "c"),
    ]));
    as_pi(&mut turns);
    let history = replayed(&[("first", "one", "x"), ("/status", "two", "y")]);
    assert_eq!(cut_after(&turns, 0, &history), before(1));
    assert!(!is_last_stored(&turns, 1));
}

#[test]
fn a_pi_cut_passes_over_a_refused_prompt_and_an_idle_compaction() {
    let mut turns = saved_turns(&saved(&[
        ("first", "one", "a"),
        ("repeat", "", ""),
        ("repeat", "two", "c"),
    ]));
    as_pi(&mut turns);
    let history = replayed(&[("first", "one", "x"), ("repeat", "two", "y")]);
    assert_eq!(cut_after(&turns, 1, &history), before(1));

    let mut records = saved(&[("first", "one", "a"), ("/compact", "", ""), ("next", "two", "c")]);
    let history = replayed(&[("first", "one", "x"), ("next", "two", "y")]);
    let mut turns = saved_turns(&records);
    as_pi(&mut turns);
    assert_eq!(cut_after(&turns, 0, &history), before(1));
    let trace = json!({ "toolCall": { "toolCallId": "troupe-trace:compaction:1" } });
    records.insert(3, record(4, "tool_call", trace));
    let mut turns = saved_turns(&records);
    as_pi(&mut turns);
    assert!(cut_after(&turns, 0, &history).is_err());
    let older = saved(&[
        ("first", "one", "a"),
        ("/compact", "Compaction completed.", "b"),
        ("next", "two", "c"),
    ]);
    let mut turns = saved_turns(&older);
    as_pi(&mut turns);
    assert!(cut_after(&turns, 0, &history).is_err());
}

#[test]
fn a_pi_cut_keeps_a_failed_prompt_that_pi_stored() {
    let mut turns = saved_turns(&saved(&[
        ("first", "one", ""),
        ("repeat", "", ""),
        ("repeat", "two", ""),
        ("last", "three", ""),
    ]));
    as_pi(&mut turns);
    let history = replayed(&[
        ("first", "one", "w"),
        ("repeat", "", "x"),
        ("repeat", "two", "y"),
        ("last", "three", "z"),
    ]);
    assert_eq!(cut_after(&turns, 1, &history), before(2));
    assert_eq!(cut_after(&turns, 2, &history), before(3));
}
