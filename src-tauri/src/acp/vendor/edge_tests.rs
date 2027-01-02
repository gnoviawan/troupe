use super::tests::{updates, Rig};
use super::*;

fn chunk(text: &str) -> Value {
    json!({ "sessionUpdate": "agent_message_chunk", "content": { "type": "text", "text": text } })
}

#[test]
fn an_error_quoted_after_other_text_stays_in_the_reply() {
    let mut rig = Rig::new("cursor", false);
    rig.open();
    rig.prompt("go");
    rig.update(chunk("The command prints:"));
    assert_eq!(rig.update(chunk("\n\nError: invalid argument")).len(), 1);
    assert_eq!(rig.end().host[0]["result"]["stopReason"], "end_turn");

    // The next turn starts over.
    rig.prompt("go");
    assert!(rig.update(chunk("\n\nError: something broke")).is_empty());
    assert_eq!(rig.end().host[0]["error"]["code"], INTERNAL);
}

#[test]
fn a_real_cursor_failure_after_other_text_fails_the_turn() {
    let mut rig = Rig::new("cursor", false);
    rig.open();
    for (said, code) in [
        ("Error: RetriableError: [internal] Protocol error", INTERNAL),
        (
            "Error: [unauthenticated] Backend rejected it",
            AUTH_REQUIRED,
        ),
        ("Please sign in to continue", AUTH_REQUIRED),
    ] {
        rig.prompt("go");
        rig.update(chunk("Partial answer"));
        assert!(rig.update(chunk(&format!("\n\n{said}"))).is_empty());
        assert_eq!(rig.end().host[0]["error"]["code"], code);
    }
}

#[test]
fn a_disconnected_cursor_subagent_has_an_unknown_state() {
    let mut rig = Rig::new("cursor", false);
    rig.open();
    rig.prompt("go");
    let spawned = rig.fx["subagent_spawned"].clone();
    rig.update(spawned);
    let mut gone = rig.fx["subagent_done"].clone();
    gone["state"] = json!("disconnected");
    assert_eq!(rig.update(gone)[0]["state"], json!({ "state": "unknown" }));
}

#[test]
fn two_chats_may_use_the_same_call_id() {
    let mut rig = Rig::new("cursor", false);
    rig.open();
    let cwd = rig.cwd();
    rig.host(4, "session/new", json!({ "cwd": cwd, "mcpServers": [] }));
    rig.agent(reply(json!(4), json!({ "sessionId": "cur-2" })));
    rig.prompt("go");
    rig.host(
        5,
        "session/prompt",
        json!({ "sessionId": "cur-2", "prompt": [] }),
    );
    let task = |about: &str| json!({ "sessionUpdate": "tool_call", "toolCallId": "t-task", "title": "Task", "rawInput": { "_toolName": "task", "description": about } });
    let other = |update: Value| {
        note(
            "session/update",
            json!({ "sessionId": "cur-2", "update": update }),
        )
    };
    rig.update(task("First"));
    assert!(rig.agent(other(task("Second"))).host.is_empty());
    let spawned = rig.fx["subagent_spawned"].clone();
    assert_eq!(rig.update(spawned)[0]["title"], "First");
    let done = json!({ "sessionUpdate": "tool_call_update", "toolCallId": "t-task", "status": "completed" });
    assert!(rig.update(done.clone()).is_empty());
    let shown = updates(rig.agent(other(done)));
    assert_eq!(shown.len(), 2, "the other chat keeps its card");
    assert_eq!(shown[0]["rawInput"]["description"], "Second");
    assert_eq!(
        rig.ask("cursor/task", json!({ "toolCallId": "t-task" }))
            .host
            .len(),
        1
    );
}

#[test]
fn the_grok_regex_tool_is_not_grok_build() {
    assert!(!installed::usable("grok-build", "grok 1.20171018.1"));
    assert!(installed::usable(
        "grok-build",
        "grok 2.0.31 (6601fc1d2a9d, public 1.0.122) [unified]"
    ));
}

#[cfg(unix)]
#[test]
fn the_version_probe_uses_the_search_path() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let script = |rel: &str, body: &str| {
        let path = dir.path().join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, body).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path
    };
    script("bin/grok", "#!/bin/sh\necho grok 1.20171018.1\n");
    script(
        "bin/troupe-test-runtime",
        "#!/bin/sh\necho 'grok 1.0.124 (abc)'\n",
    );
    let real = script(
        "home/.grok/bin/grok",
        "#!/usr/bin/env troupe-test-runtime\n",
    );
    let path = dir.path().join("bin").to_string_lossy().into_owned();
    let found = installed::find_grok(&path, Some(&dir.path().join("home")));
    assert_eq!(found, Some(real));
}

#[test]
fn a_grok_skill_shadows_no_other_skill() {
    let dir = tempfile::tempdir().unwrap();
    for rel in ["work/.grok/skills/review", "config/opencode/skills/review"] {
        let skill = dir.path().join(rel);
        std::fs::create_dir_all(&skill).unwrap();
        std::fs::write(skill.join("SKILL.md"), "body").unwrap();
    }
    let found = crate::skills::files::list_skill_files_with_roots(
        &[],
        None,
        Some(&dir.path().join("config")),
        dir.path().join("work").to_str(),
    )
    .unwrap();
    assert!(found[0].path.contains("opencode"), "{found:?}");
}
