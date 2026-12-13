use client::ws::{Command, Output};
use serde_json::{Value, json};
use troupe_protocol::ws::WsRequestType;

use super::{grouped, staged_diff};
use crate::State;
use crate::tests::{connected, projects_frame, read_reply};

const DIFF: &str = "diff --git a/src/a.rs b/src/a.rs\n--- a/src/a.rs\n+++ b/src/a.rs\n@@ -1 +1 @@\n-old\n+new\n";

fn host(path: &str) -> Value {
    match path {
        "/git/status" => json!([{ "path": "src/a.rs", "status": "modified", "staged": true }, { "path": "b.md", "status": "untracked", "staged": false }]),
        "/git/commit-context" => json!({ "branch": "main", "hasUpstream": true, "ahead": 0, "behind": 0, "stagedCount": 1, "hasHead": true, "lastSubject": "last", "lastBody": "" }),
        "/git/log" => json!([{ "hash": "abc123" }]),
        "/git/diff" => json!(DIFF),
        p if p.starts_with("/git/branch-list") => json!(["main"]),
        p if p.starts_with("/git/stash-list") => json!([]),
        _ => Value::Null,
    }
}

fn answer_all(s: &mut State) -> Vec<String> {
    let mut paths = Vec::new();
    while !s.session.git.unsent.is_empty() {
        for (task, route) in std::mem::take(&mut s.session.git.unsent) {
            let reply = host(&route.path);
            paths.push(route.path);
            s.git_replied(task, Ok(reply));
        }
    }
    paths
}

/// Alpha (`/w/alpha`) with `src/a.rs` staged, and `agent` selected when given, live there.
fn on_alpha(agent: bool) -> State {
    let mut s = connected();
    s.apply(read_reply(2, Value::Null));
    s.apply(read_reply(3, Value::Null));
    s.apply(projects_frame());
    for call in 4..=10 {
        s.apply(read_reply(call, Value::Null));
    }
    s.now = 1.0;
    s.git_tick();
    answer_all(&mut s);
    if agent {
        let acp = &mut s.session.chat.acp;
        acp.agent_configs = vec![json!({ "id": "gemini", "name": "Gemini", "command": "g" }).as_object().cloned().expect("a config")];
        acp.selected_agent_config_id = Some("gemini".into());
        acp.config_to_live_agent.insert("gemini\u{0}/w/alpha".into(), json!("agent-1"));
        acp.agent_status.insert("agent-1".into(), json!("connected"));
        acp.agents.insert("agent-1".into(), json!({ "id": "agent-1", "capabilities": {} }));
    }
    s
}

fn calls(s: &State, kind: WsRequestType) -> Vec<(u64, Value)> {
    s.session.sync
        .sent
        .iter()
        .filter_map(|c| match c {
            Command::Call { call, kind: k, payload, .. } if *k == kind => Some((*call, payload.clone())),
            _ => None,
        })
        .collect()
}

fn reply(s: &mut State, kind: WsRequestType, value: Value) {
    let (call, _) = calls(s, kind).pop().unwrap_or_else(|| panic!("no {kind:?} sent"));
    s.apply(Output::Reply { call, result: Ok(Some(value)) });
    s.flush_chat();
}

fn titles(s: &State) -> Vec<String> {
    s.toasts.visible().iter().map(|t| t.title.clone()).collect()
}

/// Generates, answers the staged diff read, then plays the agent's turn: the session
/// opens, `text` streams in, the turn ends and the prompt is acknowledged.
fn run_turn(s: &mut State, text: &str) {
    s.git_generate_message();
    assert!(s.session.git.generating);
    let paths = answer_all(s);
    assert_eq!(paths, ["/git/diff"], "one staged diff read");
    reply(s, WsRequestType::CreateSession, json!({ "sessionId": "t1" }));
    assert!(
        s.session.sync.sent.iter().any(|c| matches!(c, Command::Subscribe { session_id, .. } if session_id == "t1")),
        "the temporary session is followed before its prompt"
    );
    let (_, prompt) = calls(s, WsRequestType::SendPrompt).pop().expect("the prompt");
    let blocks = prompt["content"].to_string();
    assert!(blocks.contains("BEGIN STAGED FILE: src/a.rs"), "the prompt carries the staged diff");
    let chunk = json!({ "_onMessageChunk": [{ "agentId": "agent-1", "sessionId": "t1", "role": "agent", "content": { "type": "text", "text": text } }] });
    s.acp_step(serde_json::from_value(chunk).expect("an event"));
    let end = json!({ "_onPromptComplete": [{ "agentId": "agent-1", "sessionId": "t1", "stopReason": "end_turn" }] });
    s.acp_step(serde_json::from_value(end).expect("an event"));
    s.flush_chat();
    reply(s, WsRequestType::SendPrompt, json!({ "receipt": "accepted" }));
    assert!(s.session.git.generating, "the answer waits for the session's dispose");
    reply(s, WsRequestType::DisposeEphemeralSession, Value::Null);
}

#[test]
fn a_generated_message_fills_the_commit_box() {
    let mut s = on_alpha(true);
    assert!(s.git_can_generate());
    run_turn(&mut s, r#"{"summary":"Fix the login","description":"Retry once."}"#);
    assert_eq!(s.session.git.summary.text, "Fix the login");
    assert_eq!(s.session.git.description.text, "Retry once.");
    assert!(!s.session.git.generating);
    assert!(titles(&s).contains(&"Commit message generated".to_owned()), "{:?}", titles(&s));
    assert!(
        s.session.sync.sent.iter().any(|c| matches!(c, Command::Unsubscribe { session_id } if session_id == "t1")),
        "the disposed session is no longer followed"
    );
}

#[test]
fn an_invalid_answer_toasts_the_models_error() {
    let mut s = on_alpha(true);
    run_turn(&mut s, "not json");
    assert!(!s.session.git.generating);
    assert!(s.session.git.summary.text.is_empty());
    assert!(titles(&s).contains(&"The ACP agent returned an invalid commit message response".to_owned()), "{:?}", titles(&s));
}

#[test]
fn a_repository_change_discards_the_answer() {
    let mut s = on_alpha(true);
    s.git_generate_message();
    answer_all(&mut s);
    // A project switch mid-run moves the token on, as `git_reset_drafts` does.
    s.session.git.generation_token += 1;
    reply(&mut s, WsRequestType::CreateSession, json!({ "sessionId": "t1" }));
    let chunk = json!({ "_onMessageChunk": [{ "agentId": "agent-1", "sessionId": "t1", "role": "agent", "content": { "type": "text", "text": "{\"summary\":\"x\"}" } }] });
    s.acp_step(serde_json::from_value(chunk).expect("an event"));
    let end = json!({ "_onPromptComplete": [{ "agentId": "agent-1", "sessionId": "t1", "stopReason": "end_turn" }] });
    s.acp_step(serde_json::from_value(end).expect("an event"));
    reply(&mut s, WsRequestType::SendPrompt, json!({ "receipt": "accepted" }));
    reply(&mut s, WsRequestType::DisposeEphemeralSession, Value::Null);
    assert!(s.session.git.summary.text.is_empty());
    assert!(!s.session.git.generating);
    assert!(titles(&s).contains(&"Repository changed during generation. Generated message was discarded".to_owned()));
}

#[test]
fn a_run_that_never_opens_times_out() {
    let mut s = on_alpha(true);
    s.git_generate_message();
    answer_all(&mut s);
    assert!(s.session.git.generating);
    let (fired, next) = s.fire_retries(s.now + 1.0);
    assert!(!fired);
    assert_eq!(next, Some(s.now + 60.0), "the run's overall timer is armed");
    s.fire_retries(s.now + 61.0);
    assert!(!s.session.git.generating);
    assert!(titles(&s).contains(&"Commit message generation timed out".to_owned()), "{:?}", titles(&s));
}

#[test]
fn without_an_agent_or_staged_files_nothing_is_read() {
    let mut s = on_alpha(false);
    s.git_generate_message();
    assert!(!s.session.git.generating);
    assert!(s.session.git.unsent.is_empty());
    assert!(titles(&s).contains(&"Configure and select an ACP agent before generating a commit message".to_owned()));
}

#[test]
fn while_generating_the_write_controls_are_off() {
    let mut s = on_alpha(true);
    s.session.git.summary = rune::TextEdit::new("fix");
    assert!(s.git_can_commit());
    s.git_generate_message();
    assert!(s.session.git.busy());
    assert!(!s.git_can_commit());
    assert!(!s.git_can_generate());
    s.git_push("/w/alpha".into());
    assert!(!s.session.git.pushing);
}

#[test]
fn the_staged_diff_wraps_each_file_and_drops_empty_ones() {
    let sections = vec![("a.rs".to_owned(), "d1".to_owned()), ("b.rs".to_owned(), "  ".to_owned()), ("c.rs".to_owned(), "d3".to_owned())];
    assert_eq!(
        staged_diff(&sections),
        "--- BEGIN STAGED FILE: a.rs ---\nd1\n--- END STAGED FILE: a.rs ---\n\n--- BEGIN STAGED FILE: c.rs ---\nd3\n--- END STAGED FILE: c.rs ---"
    );
    assert_eq!(grouped(120_000), "120,000");
    assert_eq!(grouped(1_234_567), "1,234,567");
    assert_eq!(grouped(999), "999");
}

/// Starts a generation and answers its staged diff read with `diff` (an error for `Err`).
fn generate_with(s: &mut State, diff: Result<Value, &str>) {
    s.git_generate_message();
    assert!(s.session.git.generating);
    let calls = std::mem::take(&mut s.session.git.unsent);
    for (task, route) in calls {
        let reply = match (route.path.as_str(), &diff) {
            ("/git/diff", Ok(d)) => Ok(d.clone()),
            ("/git/diff", Err(e)) => Err(client::http::HttpError::Network((*e).to_owned())),
            (p, _) => Ok(host(p)),
        };
        s.git_replied(task, reply);
    }
}

fn kept(s: &State) -> bool {
    s.session.git.cache.diff("/w/alpha", "src/a.rs", true).is_some() || s.session.git.cache.diff_error("/w/alpha", "src/a.rs", true).is_some()
}

#[test]
fn an_over_limit_diff_fails_and_is_not_kept() {
    let mut s = on_alpha(true);
    let huge = format!("{DIFF}{}", "+x\n".repeat(50_000));
    generate_with(&mut s, Ok(json!(huge)));
    assert!(!s.session.git.generating);
    assert!(calls(&s, WsRequestType::CreateSession).is_empty(), "nothing goes to the agent");
    assert!(
        titles(&s).iter().any(|t| t.starts_with("The staged diff is too large to generate safely (150,") && t.ends_with("characters; limit 120,000)")),
        "{:?}",
        titles(&s)
    );
    assert!(!kept(&s), "the staged diff is dropped from the cache");
}

#[test]
fn a_failed_diff_read_fails_the_generation_and_is_not_kept() {
    let mut s = on_alpha(true);
    generate_with(&mut s, Err("disk gone"));
    assert!(!s.session.git.generating);
    assert!(titles(&s).contains(&"disk gone".to_owned()), "{:?}", titles(&s));
    assert!(!kept(&s));
}

#[test]
fn a_staged_set_changed_mid_read_fails_the_generation() {
    let mut s = on_alpha(true);
    s.git_generate_message();
    let diff = s.session.git.unsent.iter().position(|(_, r)| r.path == "/git/diff").expect("the staged diff read");
    let (task, _) = s.session.git.unsent.remove(diff);
    // Another file gets staged while the read is out.
    s.git_step(model::git::Event::RefreshWorkingCopy("/w/alpha".into()));
    for (t, route) in std::mem::take(&mut s.session.git.unsent) {
        let reply = match route.path.as_str() {
            "/git/status" => json!([{ "path": "src/a.rs", "status": "modified", "staged": true }, { "path": "b.md", "status": "added", "staged": true }]),
            p => host(p),
        };
        s.git_replied(t, Ok(reply));
    }
    s.git_replied(task, Ok(json!(DIFF)));
    assert!(!s.session.git.generating);
    assert!(calls(&s, WsRequestType::CreateSession).is_empty());
    assert!(titles(&s).contains(&"Staged files or repository changed during generation. Retry".to_owned()), "{:?}", titles(&s));
    assert!(!kept(&s));
}

#[test]
fn a_sent_generation_keeps_no_staged_diff() {
    let mut s = on_alpha(true);
    generate_with(&mut s, Ok(json!(DIFF)));
    assert!(!calls(&s, WsRequestType::CreateSession).is_empty(), "the diff went to the agent");
    assert!(!kept(&s), "the prompt holds its own copy; the cache does not");
}

#[test]
fn the_launchers_agent_is_the_selected_one_generate_message_uses() {
    let mut s = on_alpha(false);
    s.agents_loaded(Some(json!([{ "id": "codex", "name": "Codex" }, { "id": "gemini", "name": "Gemini" }])));
    s.last_agent_loaded(Some(json!({ "agentId": "gemini", "mode": "acp" })));
    assert_eq!(s.session.chat.acp.selected_agent_config_id.as_deref(), Some("gemini"), "the saved pick is restored");
    assert!(s.git_has_usable_agent());
    let launcher = crate::composer::Host::Launcher("p-a".into());
    s.composer_pick_agent(&launcher, "codex", &mut rune::Tx::default());
    assert_eq!(s.session.chat.acp.selected_agent_config_id.as_deref(), Some("codex"), "a launcher pick selects its agent");
    s.agents_loaded(Some(json!([])));
    assert!(!s.git_has_usable_agent(), "with no agent configured, none is selected");
    s.git_generate_message();
    assert!(titles(&s).contains(&"Configure and select an ACP agent before generating a commit message".to_owned()));
}
