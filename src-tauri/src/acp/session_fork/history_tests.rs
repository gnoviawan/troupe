use super::*;

fn log(entries: &[(&str, Value)]) -> Vec<PersistedEventRecord> {
    entries
        .iter()
        .enumerate()
        .map(|(n, (type_, payload))| {
            let mut payload = payload.clone();
            payload["agentId"] = json!("a");
            payload["sessionId"] = json!("old");
            PersistedEventRecord {
                schema_version: 1,
                session_id: "old".into(),
                // Gaps, as live-only events leave them.
                seq: (n as u64 + 1) * 10,
                type_: (*type_).into(),
                recorded_at: 100 + n as u64,
                payload,
            }
        })
        .collect()
}

fn kinds(records: &[PersistedEventRecord]) -> Vec<&str> {
    records.iter().map(|r| r.type_.as_str()).collect()
}

#[test]
fn only_the_transcript_before_the_cut_is_kept() {
    let source = log(&[
        ("session_created", json!({})),
        ("user_prompt", json!({ "turnId": "1" })),
        ("session_info_update", json!({ "title": "T" })),
        (
            "tool_call",
            json!({ "toolCall": { "toolCallId": "c", "diffStat": { "added": 1, "removed": 0 },
            "_meta": { "termul/subagent": { "rootSessionId": "old" } } } }),
        ),
        (
            "prompt_complete",
            json!({ "turnId": "1", "stopReason": "end_turn" }),
        ),
        ("claude_limit_action", json!({})),
        ("user_prompt", json!({ "turnId": "2" })),
        ("commands_update", json!({ "availableCommands": [] })),
    ]);
    let controls = SessionControls {
        config_options: Some(json!([])),
        modes: Some(json!({ "currentModeId": "plan", "availableModes": [] })),
        models: None,
        controls_seq: 70,
    };
    let fork = forked_log(&source, Some(70), "new", Some(&controls), 999);
    assert_eq!(
        kinds(&fork),
        [
            "session_created",
            "commands_update",
            "user_prompt",
            "tool_call",
            "prompt_complete"
        ]
    );
    for (n, record) in fork.iter().enumerate() {
        assert_eq!(record.seq, n as u64 + 1);
        assert_eq!(record.session_id, "new");
        assert_eq!(record.payload["sessionId"], "new");
    }
    assert_eq!(fork[2].recorded_at, 101);
    let call = &fork[3].payload["toolCall"];
    assert_eq!(
        call["diffStat"]["added"], 1,
        "a saved tool call is not reduced again"
    );
    assert_eq!(call["_meta"]["termul/subagent"]["rootSessionId"], "new");
    let kept = crate::acp::session_payload::ControlsFold::of_records(&fork)
        .controls()
        .unwrap();
    assert_eq!(kept.modes, controls.modes);
    assert_eq!(kept.config_options, controls.config_options);
}

#[test]
fn an_open_turn_ends_in_the_fork() {
    let source = log(&[("user_prompt", json!({ "turnId": "1" }))]);
    let fork = forked_log(&source, None, "new", None, 999);
    assert_eq!(kinds(&fork), ["user_prompt", "prompt_complete"]);
    assert_eq!(fork[1].payload["turnId"], "1");
    assert_eq!(fork[1].payload["stopReason"], "cancelled");
}
