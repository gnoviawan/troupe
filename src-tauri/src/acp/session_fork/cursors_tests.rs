use serde_json::json;

use super::*;

fn record(seq: u64, type_: &str, payload: Value) -> PersistedEventRecord {
    PersistedEventRecord {
        schema_version: 1,
        session_id: "s".into(),
        seq,
        type_: type_.into(),
        recorded_at: seq,
        payload,
    }
}

/// `(prompt, reply id)` pairs as Troupe saved them.
fn saved(turns: &[(&str, &str)]) -> Vec<SavedTurn> {
    let mut records = Vec::new();
    for (n, (text, reply)) in turns.iter().enumerate() {
        let seq = n as u64 * 2 + 1;
        records.push(record(
            seq,
            "user_prompt",
            json!({ "turnId": format!("t{n}"), "content": [{ "type": "text", "text": text }] }),
        ));
        if !reply.is_empty() {
            records.push(record(
                seq + 1,
                "message_chunk",
                json!({ "role": "agent", "messageId": reply, "content": { "type": "text", "text": "ok" } }),
            ));
        }
    }
    saved_turns(&records)
}

fn cursor(id: &str) -> Value {
    json!({ "sessionUpdate": "cursor_update", "cursorId": format!("before:{id}"),
        "capabilities": { "fork": {} },
        "anchor": { "type": "user_message", "messageId": id, "position": "before" } })
}

fn chunk(kind: &str, id: &str, text: &str) -> Value {
    json!({ "sessionUpdate": kind, "messageId": id, "content": { "type": "text", "text": text } })
}

/// The same pairs as Claude replays them: the cursor follows its message.
fn replayed(turns: &[(&str, &str)]) -> Vec<ReplayedTurn> {
    let mut replay = Replay::default();
    for (n, (text, reply)) in turns.iter().enumerate() {
        let id = format!("u{n}");
        replay.push(&chunk("user_message_chunk", &id, text));
        if n > 0 {
            replay.push(&cursor(&id));
        }
        if !reply.is_empty() {
            replay.push(&chunk("agent_message_chunk", reply, "ok"));
        }
    }
    replay.finish()
}

fn before(n: usize) -> Result<String, NoCursor> {
    Ok(format!("before:u{n}"))
}

#[test]
fn saved_turns_carry_the_ids_clients_know() {
    let turns = saved_turns(&[
        record(1, "user_prompt", json!({ "turnId": "a", "content": [] })),
        record(2, "user_steer", json!({ "steerId": "b", "content": [] })),
        record(3, "user_prompt", json!({ "turnId": null, "content": [] })),
        record(4, "user_steer", json!({ "content": [] })),
    ]);
    let ids: Vec<_> = turns.iter().map(|t| (t.id.as_str(), t.steered)).collect();
    assert_eq!(
        ids,
        [
            ("turn:a", false),
            ("steer:b", true),
            ("user:seq-3", false),
            ("steer:seq-4", true)
        ]
    );
}

#[test]
fn reply_ids_tell_repeated_prompts_apart() {
    // The first "again" never reached Claude.
    let mine = saved(&[
        ("start", "m0"),
        ("again", ""),
        ("again", "m1"),
        ("end", "m2"),
    ]);
    let theirs = replayed(&[("start", "m0"), ("again", "m1"), ("end", "m2")]);
    assert_eq!(cursor_before(&mine, &theirs, 2), before(1));
    assert_eq!(cursor_before(&mine, &theirs, 1), Err(NoCursor::Unknown));
    assert_eq!(cursor_before(&mine, &theirs, 3), before(2));
}

#[test]
fn reply_ids_win_over_other_words() {
    let mine = saved(&[("shown", "m0"), ("also shown", "m1")]);
    let theirs = replayed(&[("sent", "m0"), ("sent too", "m1")]);
    assert_eq!(cursor_before(&mine, &theirs, 1), before(1));
}

#[test]
fn text_decides_without_ids() {
    let mine = saved(&[
        ("one", ""),
        ("/context", ""),
        ("two\n  words", ""),
        ("three", ""),
    ]);
    let theirs = replayed(&[("one", ""), ("two words", ""), ("three", "")]);
    assert_eq!(cursor_before(&mine, &theirs, 1), Err(NoCursor::Unknown));
    assert_eq!(cursor_before(&mine, &theirs, 2), before(1));
    assert_eq!(cursor_before(&mine, &theirs, 3), before(2));
}

#[test]
fn place_decides_between_sure_matches_only() {
    let mine = saved(&[("a", "m0"), ("/compact", ""), ("shown", ""), ("z", "m9")]);
    let theirs = replayed(&[("a", "m0"), ("sent", ""), ("z", "m9")]);
    assert_eq!(cursor_before(&mine, &theirs, 2), before(1));
    assert_eq!(cursor_before(&mine, &theirs, 1), Err(NoCursor::Unknown));

    let mine = saved(&[("a", ""), ("b", "")]);
    let theirs = replayed(&[("x", ""), ("y", "")]);
    assert_eq!(cursor_before(&mine, &theirs, 1), Err(NoCursor::Unknown));
}

#[test]
fn the_first_message_claude_kept_has_no_cursor() {
    let mine = saved(&[("/usage", ""), ("hello", "m1")]);
    let theirs = replayed(&[("hello", "m1")]);
    assert_eq!(cursor_before(&mine, &theirs, 1), Err(NoCursor::First));
}

#[test]
fn a_handoff_before_the_text_still_matches() {
    let mine = saved(&[("first", ""), ("fix the build", "")]);
    let theirs = replayed(&[
        ("first", ""),
        ("# Conversation handoff\n\n...\n\n---\n\nfix the build", ""),
    ]);
    assert_eq!(cursor_before(&mine, &theirs, 1), before(1));
}

#[test]
fn blocks_cursors_and_notes_of_a_replay() {
    let note =
        crate::acp::host_mcp::contract::note(crate::acp::host_mcp::contract::Told::Nothing, false)
            .unwrap();
    let mut replay = Replay::default();
    replay.push(&chunk("user_message_chunk", "u0", "one"));
    replay.push(&cursor("u1"));
    replay.push(&chunk("user_message_chunk", "u1", "two"));
    replay.push(&chunk("user_message_chunk", "u1", &note));
    replay.push(&chunk(
        "user_message_chunk",
        "u1",
        "\n<context ref=\"file:///a\">\nx\n</context>",
    ));
    let mut child = chunk("user_message_chunk", "c", "child");
    child["_meta"] = json!({ "claudeCode": { "parentToolUseId": "t" } });
    replay.push(&child);
    replay.push(&chunk(
        "user_message_chunk",
        "u2",
        "[Request interrupted by user]",
    ));
    replay.push(&json!({ "sessionUpdate": "tool_call", "toolCallId": "call" }));
    replay.push(&chunk("user_message_chunk", "u3", "three"));
    let mut read_only = cursor("u3");
    read_only["capabilities"] = json!({ "read": {} });
    replay.push(&read_only);
    let turns = replay.finish();
    assert_eq!(turns.len(), 3);
    assert_eq!(turns[1].turn.text, "two");
    assert_eq!(turns[1].turn.after, ["t:call"]);
    assert_eq!(turns[1].cursor.as_deref(), Some("before:u1"));
    assert_eq!(turns[2].cursor, None);
}

#[test]
fn crossing_ids_keep_the_longest_run() {
    assert_eq!(
        longest_rising(&[(0, 0), (1, 5), (2, 1), (3, 2)]),
        [(0, 0), (2, 1), (3, 2)]
    );
}
