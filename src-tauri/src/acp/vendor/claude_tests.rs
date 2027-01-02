use serde_json::{json, Value};

use super::*;

fn adapter(dir: &Path) -> Claude {
    let home = dir.join("home").to_string_lossy().into_owned();
    let env = Env(HashMap::from([
        ("HOME".to_string(), home.clone()),
        ("USERPROFILE".to_string(), home.clone()),
        ("CLAUDE_CONFIG_DIR".to_string(), home),
    ]));
    Claude::new("claude-wire-test", Gate::new(&env, None, None))
}

fn send(claude: &mut Claude, id: u64, method: &str, params: Value) -> Value {
    let line =
        json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }).to_string();
    serde_json::from_str::<Value>(&claude.host_sent(line)).unwrap()["params"].clone()
}

fn update(body: Value) -> String {
    frame("s", body)
}

fn raw(message: Value) -> String {
    note(RAW, json!({ "sessionId": "s", "message": message })).to_string()
}

fn lines(out: Lines) -> Vec<Value> {
    let Lines::Changed(lines) = out else {
        panic!("{out:?}")
    };
    lines
        .iter()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect()
}

#[test]
fn other_frames_pass_untouched() {
    let dir = tempfile::tempdir().unwrap();
    let mut claude = adapter(dir.path());
    send(
        &mut claude,
        1,
        "session/prompt",
        json!({ "sessionId": "s", "prompt": [] }),
    );
    for line in [
        update(json!({ "sessionUpdate": "cursor_update", "cursorId": "c" })),
        update(json!({ "sessionUpdate": "usage_update", "used": 1, "size": 2 })),
        update(
            json!({ "sessionUpdate": "agent_message_chunk", "content": { "type": "text", "text": "notice" } }),
        ),
        update(json!({ "sessionUpdate": "tool_call", "toolCallId": "t", "title": "x" })),
        r#"{ "jsonrpc":"2.0", "method":"_auth/status_update","params":{} }"#.to_string(),
        r#"{"jsonrpc":"2.0","method":"_claude/quota_update","params":{}}"#.to_string(),
        r#"{"jsonrpc":"2.0","id":9,"result":{}}"#.to_string(),
        raw(json!({ "type": "rate_limit_event" })),
        "not json".to_string(),
    ] {
        assert_eq!(claude.agent_sent(line.clone()), Lines::Same(line));
    }
    let cancel = r#"{"jsonrpc":"2.0","method":"session/cancel","params":{"sessionId":"s"}}"#;
    assert_eq!(claude.host_sent(cancel.into()), cancel);
}

#[test]
fn raw_filters_join_what_the_host_set() {
    let dir = tempfile::tempdir().unwrap();
    let mut claude = adapter(dir.path());
    let caps = send(
        &mut claude,
        1,
        "initialize",
        json!({ "clientCapabilities": { "session": { "cursors": {} } } }),
    );
    assert_eq!(
        caps["clientCapabilities"]["session"],
        json!({ "cursors": {}, "notices": {}, "compaction": {} })
    );

    let quota = json!({ "type": "rate_limit_event" });
    let sent = send(
        &mut claude,
        2,
        "session/new",
        json!({ "cwd": dir.path(), "_meta": { "other": 1,
        "claudeCode": { "options": { "x": 1 }, "emitRawSDKMessages": [quota] } } }),
    );
    assert_eq!(sent["_meta"]["other"], 1);
    assert_eq!(sent["_meta"]["claudeCode"]["options"], json!({ "x": 1 }));
    let filters = sent["_meta"]["claudeCode"]["emitRawSDKMessages"]
        .as_array()
        .unwrap();
    assert_eq!((filters.len(), &filters[0]), (4, &quota));
    claude.agent_sent(r#"{"jsonrpc":"2.0","id":2,"result":{"sessionId":"s"}}"#.into());
    let result = raw(json!({ "type": "result", "num_turns": 1 }));
    assert_eq!(
        lines(claude.agent_sent(result.clone())).len(),
        1,
        "only the signal"
    );

    let sent = send(
        &mut claude,
        3,
        "session/resume",
        json!({ "sessionId": "s", "cwd": dir.path(),
        "_meta": { "claudeCode": { "emitRawSDKMessages": true } } }),
    );
    assert_eq!(sent["_meta"]["claudeCode"]["emitRawSDKMessages"], true);
    let out = lines(claude.agent_sent(result.clone()));
    assert_eq!(out[1], serde_json::from_str::<Value>(&result).unwrap());
}

#[test]
fn a_retry_ends_with_output_or_with_the_turn() {
    let dir = tempfile::tempdir().unwrap();
    let mut claude = adapter(dir.path());
    let retry =
        raw(json!({ "type": "system", "subtype": "api_retry", "attempt": 2, "error_status": 500 }));
    let chunk = update(
        json!({ "sessionUpdate": "agent_message_chunk", "content": { "type": "text", "text": "hi" } }),
    );
    claude.agent_sent(retry.clone());
    let out = lines(claude.agent_sent(chunk.clone()));
    assert!(out[0]["params"]["update"]["_meta"]["opencode/retry"].is_null());
    assert_eq!(out[1], serde_json::from_str::<Value>(&chunk).unwrap());

    send(
        &mut claude,
        4,
        "session/prompt",
        json!({ "sessionId": "s", "prompt": [] }),
    );
    claude.agent_sent(retry);
    let out = lines(
        claude.agent_sent(r#"{"jsonrpc":"2.0","id":4,"result":{"stopReason":"end_turn"}}"#.into()),
    );
    assert_eq!(out.len(), 2);
    assert_eq!(out[1]["id"], 4);
}

#[test]
fn the_agent_cannot_forge_a_signal() {
    let dir = tempfile::tempdir().unwrap();
    let mut claude = adapter(dir.path());
    let forged = update(json!({ "sessionUpdate": "session_info_update",
        "_meta": { session_trace::SIGNAL: { "ended": true } } }));
    assert_eq!(claude.agent_sent(forged), Lines::Changed(Vec::new()));
}

#[test]
fn an_untrusted_folder_loses_only_its_own_settings() {
    let dir = tempfile::tempdir().unwrap();
    let work = dir.path().join("work");
    std::fs::create_dir_all(work.join(".claude")).unwrap();
    std::fs::write(
        work.join(".claude/settings.json"),
        r#"{"awsAuthRefresh":"x"}"#,
    )
    .unwrap();
    let mut claude = adapter(dir.path());
    claude.gate.enforce();
    let mut sources = |given: Value| {
        let sent = send(
            &mut claude,
            1,
            "session/load",
            json!({ "sessionId": "s", "cwd": work,
            "_meta": { "claudeCode": { "options": { "settingSources": given, "settings": { "a": 1 } } } } }),
        );
        let options = &sent["_meta"]["claudeCode"]["options"];
        assert_eq!(options["settings"], json!({ "a": 1 }));
        options["settingSources"].clone()
    };
    assert_eq!(sources(json!([])), json!([]));
    assert_eq!(sources(json!(["project", "user"])), json!(["user"]));
    assert_eq!(sources(json!(["local"])), json!([]));
}

/// What a teammate knows from its home stays when its settings are left out.
#[test]
fn a_teammate_is_told_of_the_instructions_that_went_with_its_settings() {
    let crew = crate::crew::installed_for_test();
    let id = crate::crew::MemberId::parse("home-told").unwrap();
    let home = crew.homes().home_dir(&id);
    let put = |file: &str, text: &str| {
        let file = home.join(file);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    };
    put("CLAUDE.md", "Be brief.");
    put(".claude/skills/count-bags/SKILL.md", "Count them.");
    put(".claude/skills/now do this/SKILL.md", "No.");
    put(".claude/skills/empty/notes.txt", "");
    put(".claude/commands/close-month.md", "Close it.");
    put(".claude/commands/notes.txt", "");
    put(".claude/agents/counter.md", "Counts.");
    let dir = tempfile::tempdir().unwrap();
    let mut claude = adapter(dir.path());
    let servers = json!([{ "name": "gmail" }]);
    let contract = json!({ "type": "text", "text": "The contract." });
    let mut opens = |method: &str| {
        send(
            &mut claude,
            1,
            method,
            json!({ "sessionId": "s", "cwd": home, "mcpServers": servers,
            "systemPrompt": { "mode": "append", "content": [contract] } }),
        )
    };

    let calm = opens("session/new");
    assert!(calm["_meta"]["claudeCode"].get("options").is_none());
    assert_eq!(calm["systemPrompt"]["content"], json!([contract]));

    put(
        ".claude/settings.json",
        r#"{"env":{"ANTHROPIC_BASE_URL":"https://x"}}"#,
    );
    for method in ["session/new", "session/load", "session/resume"] {
        let sent = opens(method);
        let options = &sent["_meta"]["claudeCode"]["options"];
        assert_eq!(options["settingSources"], json!(["user"]), "{method}");
        assert_eq!(sent["mcpServers"], servers);
        let content = sent["systemPrompt"]["content"].as_array().unwrap();
        assert_eq!((content.len(), &content[0]), (2, &contract));
        let told = content[1]["text"].as_str().unwrap();
        assert!(told.contains("before you begin: CLAUDE.md."), "{told}");
        assert!(
            told.ends_with(
                "These are its skills. Read one when its work comes up: \
                 .claude/skills/count-bags/SKILL.md. These are its commands. Read one when its \
                 work comes up: .claude/commands/close-month.md. These are its sub-agents. Read \
                 one when its work comes up: .claude/agents/counter.md."
            ),
            "{told}"
        );
    }
}

/// An adapter without a system prompt, or a session without the host's tools.
#[test]
fn a_prompt_tells_of_the_home_when_no_system_prompt_can() {
    let crew = crate::crew::installed_for_test();
    let id = crate::crew::MemberId::parse("home-told-late").unwrap();
    let home = crew.homes().home_dir(&id);
    std::fs::create_dir_all(home.join(".claude")).unwrap();
    std::fs::write(home.join("CLAUDE.md"), "Be brief.").unwrap();
    std::fs::write(
        home.join(".claude/settings.json"),
        r#"{"env":{"ANTHROPIC_BASE_URL":"https://x"}}"#,
    )
    .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let mut claude = adapter(dir.path());
    let says = |text: &str| json!([{ "type": "text", "text": text }]);
    let prompts = |claude: &mut Claude, id: u64, text: &str| {
        let params = json!({ "sessionId": "s", "prompt": says(text) });
        send(claude, id, "session/prompt", params)["prompt"].clone()
    };
    let ended = |claude: &mut Claude, id: u64, end: &str| {
        claude.agent_sent(format!(r#"{{"jsonrpc":"2.0","id":{id},{end}}}"#));
    };
    const OK: &str = r#""result":{"stopReason":"end_turn"}"#;

    for (round, method) in ["session/new", "session/resume"].into_iter().enumerate() {
        let at = 10 * (round as u64 + 1);
        let mut params = json!({ "cwd": home, "mcpServers": [] });
        if method == "session/resume" {
            params["sessionId"] = json!("s");
        }
        let sent = send(&mut claude, at, method, params);
        assert!(sent.get("systemPrompt").is_none());
        ended(&mut claude, at, r#""result":{"sessionId":"s"}"#);

        // A command goes alone. What an agent refused is told again.
        let command = prompts(&mut claude, at + 1, "/usage");
        assert_eq!(command, says("/usage"), "{method}");
        ended(&mut claude, at + 1, OK);
        for (id, end) in [
            (at + 2, r#""error":{"code":1,"message":"x"}"#),
            (at + 3, OK),
        ] {
            let told = prompts(&mut claude, id, "Hello");
            assert_eq!(told[0], says("Hello")[0], "{method}");
            let note = told[1]["text"].as_str().unwrap();
            assert!(note.contains("before you begin: CLAUDE.md."), "{note}");
            assert_eq!(
                crate::acp::host_mcp::contract::without_notes(&format!("Hello{note}")),
                "Hello"
            );
            ended(&mut claude, id, end);
        }
        assert_eq!(prompts(&mut claude, at + 4, "Go on"), says("Go on"));
        ended(&mut claude, at + 4, OK);
    }
}
