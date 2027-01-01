//! The `chat_details` watch over the production relay loop: a connection that
//! never subscribed to a session learns what the chat asks, what it does, why
//! its last turn failed and what it said last.

use super::carrier::Peer;
use super::chat_activity_tests::{emit, hold_host, ticket_host};
use super::wire::{authenticate, request, ChannelPeer, Wire};
use super::*;
use crate::acp::manager::FakeTurn;
use crate::web::permissions::PermissionRendezvous;

const INSTANT: Duration = Duration::from_millis(50);
/// Longer than the pace of every change but `ask`.
const A_PACE: Duration = Duration::from_millis(1_100);

async fn watch_details<W: Wire>(wire: &mut W, id: &str) {
    let reply = request(wire, id, "watch", json!({ "watch": "chat_details" })).await;
    assert_eq!(reply["ok"], true, "{reply}");
    assert_eq!(reply["payload"]["revision"]["n"], 1, "{reply}");
}

fn frames<W: Wire>(wire: &W) -> Vec<Value> {
    let mut frames = wire.events_of("watch");
    frames.retain(|frame| frame["watch"] == "chat_details");
    frames
}

fn deltas<W: Wire>(wire: &W) -> Vec<Value> {
    let frames = frames(wire).into_iter();
    frames
        .filter_map(|frame| frame.get("delta").cloned())
        .collect()
}

/// `details` without the times, which are the wall clock's.
fn timeless(mut details: Value) -> Value {
    for field in ["ask", "step"] {
        if let Some(part) = details[field].as_object_mut() {
            let since = part.remove("since").and_then(|since| since.as_u64());
            assert!(since > Some(0), "{field} says since when");
        }
    }
    details
}

/// What a client holds of the session after applying the frames in order.
fn details<W: Wire>(wire: &W) -> Option<Value> {
    let mut held = None;
    for frame in frames(wire) {
        if let Some(state) = frame.get("state") {
            held = state["sessions"].get(SESSION).cloned();
        }
        if let Some(delta) = frame.get("delta") {
            assert_eq!(delta["sessionId"], SESSION);
            let mut fields = delta.as_object().cloned().expect("delta object");
            fields.remove("sessionId");
            let nothing = fields.values().all(Value::is_null);
            held = (!nothing).then_some(Value::Object(fields));
        }
    }
    held.map(timeless)
}

fn only(field: &str, value: Value) -> Option<Value> {
    let mut details = json!({ "ask": null, "step": null, "failure": null, "last": null });
    details[field] = value;
    Some(details)
}

fn step(text: &str) -> Option<Value> {
    only("step", json!({ "text": text, "tool": "execute" }))
}

fn prompt(host: &Host) {
    host.relay
        .record_user_prompt(SESSION, json!({ "agentId": AGENT, "sessionId": SESSION }));
}

fn call(host: &Host, title: &str) {
    let tool = json!({ "toolCallId": "t1", "title": title, "kind": "execute" });
    emit(
        host,
        Some(SESSION),
        "acp:tool_call",
        json!({ "agentId": AGENT, "sessionId": SESSION, "toolCall": tool }),
    );
}

fn update(host: &Host, update: Value) {
    emit(
        host,
        Some(SESSION),
        "acp:tool_call_update",
        json!({ "agentId": AGENT, "sessionId": SESSION, "update": update }),
    );
}

fn retitle(host: &Host, title: &str) {
    update(host, json!({ "toolCallId": "t1", "title": title }));
}

fn say(host: &Host, text: &str) {
    let content = json!({ "type": "text", "text": text });
    emit(
        host,
        Some(SESSION),
        "acp:message_chunk",
        json!({ "agentId": AGENT, "sessionId": SESSION, "role": "agent", "content": content }),
    );
}

fn end_turn(host: &Host) {
    emit(
        host,
        Some(SESSION),
        "acp:prompt_complete",
        json!({
            "agentId": AGENT, "sessionId": SESSION, "turnId": "turn-1", "stopReason": "end_turn"
        }),
    );
}

fn ask_to_run(host: &Host, agent_id: &str, request_id: &str, command: &str) {
    ask_with(host, agent_id, request_id, json!({ "command": command }));
}

fn ask_with(host: &Host, agent_id: &str, request_id: &str, input: Value) {
    let tool = json!({ "toolCallId": request_id, "kind": "execute", "rawInput": input });
    emit(
        host,
        Some(SESSION),
        "acp:permission_request",
        json!({
            "agentId": agent_id, "sessionId": SESSION, "requestId": request_id, "toolCall": tool,
            "options": [{ "optionId": "allow", "name": "Allow once", "kind": "allow_once" }],
        }),
    );
}

fn run_ask(agent_id: &str, request_id: &str, command: &str, count: u64) -> Value {
    json!({
        "kind": "permission",
        "requestId": request_id,
        "agentId": agent_id,
        "tool": "execute",
        "text": command,
        "cut": false,
        "options": [{ "optionId": "allow", "name": "Allow once", "kind": "allow_once" }],
        "count": count,
    })
}

async fn an_unsubscribed_watcher_follows_the_turn<W: Wire>() {
    let (host, release, entered) = hold_host();
    let mut watcher = W::open(&host);
    authenticate(&mut watcher).await;
    watch_details(&mut watcher, "w").await;
    assert_eq!(frames(&watcher)[0]["state"], json!({ "sessions": {} }));

    let mut prompter = host.connect();
    prompter.authenticate().await;
    prompter.subscribe("sub").await;
    prompter.send_prompt_request("p1", "turn-1");
    entered.await.expect("turn entered the fake agent");
    call(&host, "Run the tests");
    watcher.read_for(INSTANT).await;
    assert_eq!(details(&watcher), step("Run the tests"));

    update(
        &host,
        json!({
            "toolCallId": "t1", "kind": "edit", "status": "completed",
            "locations": [{ "path": "/p/CHANGELOG.md" }],
        }),
    );
    say(&host, "Draft is in CHANGELOG.md\nMore below.");
    release.send(()).expect("release the held turn");
    prompter.peer.wait_event("prompt_complete").await;
    watcher.read_for(A_PACE).await;
    let last = only(
        "last",
        json!({ "text": "Draft is in CHANGELOG.md", "files": 1 }),
    );
    assert_eq!(details(&watcher), last);

    let mut late = W::open(&host);
    authenticate(&mut late).await;
    watch_details(&mut late, "w").await;
    assert_eq!(details(&late), last, "the first state says the same");
}

on_both_carriers!(an_unsubscribed_watcher_follows_the_turn);

#[tokio::test(start_paused = true)]
async fn an_ask_goes_out_at_once_and_the_next_one_follows_its_answer() {
    let host = ticket_host();
    let mut watcher = host.connect();
    watcher.authenticate().await;
    watch_details(&mut watcher.peer, "w").await;

    ask_to_run(&host, AGENT, "perm-1", "rm -rf dist");
    watcher.peer.read_for(INSTANT).await;
    let first = |count| only("ask", run_ask(AGENT, "perm-1", "rm -rf dist", count));
    assert_eq!(details(&watcher.peer), first(1), "no prompt came before it");
    ask_to_run(&host, AGENT, "perm-2", "bun run build");
    watcher.peer.read_for(INSTANT).await;
    assert_eq!(details(&watcher.peer), first(2));

    for (id, request_id, then) in [
        (
            "r1",
            "perm-1",
            only("ask", run_ask(AGENT, "perm-2", "bun run build", 1)),
        ),
        ("r2", "perm-2", None),
    ] {
        let answer = json!({ "requestId": request_id, "optionId": "allow" });
        let answered = watcher.request(id, "respond_permission", answer).await;
        assert_eq!(answered["ok"], true, "{answered}");
        watcher.peer.read_for(INSTANT).await;
        assert_eq!(details(&watcher.peer), then);
    }
}

/// The host knows the folder of a chat from its saved record.
#[tokio::test(start_paused = true)]
async fn a_command_is_whole_only_in_the_folder_of_its_chat() {
    let root = std::env::temp_dir().join(format!("troupe-chat-details-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&root).unwrap();
    let persistence = crate::acp::SessionPersistence::open(root.join("sessions"))
        .await
        .unwrap();
    persistence
        .register_session(crate::acp::SessionRegistration {
            session_id: SESSION.to_string(),
            runtime_agent_id: Some(AGENT.to_string()),
            cwd: root.clone(),
            ..Default::default()
        })
        .await
        .unwrap();
    let relay = Arc::new(WsRelaySink::with_persistence(8, persistence.clone()));
    let acp = Arc::new(AcpManager::new(vec![relay.clone()]));
    relay.set_rendezvous(Arc::new(PermissionRendezvous::new(Arc::clone(&acp))));
    let host = Host::from_parts(relay, acp, HistoryMode::Server);
    let mut watcher = host.connect();
    watcher.authenticate().await;
    watch_details(&mut watcher.peer, "w").await;

    for (id, cwd, cut) in [
        ("perm-1", root.clone(), false),
        ("perm-2", root.join("sub"), true),
    ] {
        let input = json!({ "command": "rm -rf *", "cwd": cwd });
        ask_with(&host, AGENT, id, input);
        watcher.peer.read_for(INSTANT).await;
        let mut ask = run_ask(AGENT, id, "rm -rf *", 1);
        ask["cut"] = json!(cut);
        assert_eq!(details(&watcher.peer), only("ask", ask));
        host.relay.release_session_tickets(SESSION, None);
        watcher.peer.read_for(INSTANT).await;
        assert_eq!(details(&watcher.peer), None);
    }
    persistence.shutdown().await.unwrap();
    let _ = std::fs::remove_dir_all(root);
}

/// Saved chat folders are canonical. A command may name that folder through a
/// symlink or another alias of the same path.
#[tokio::test(start_paused = true)]
async fn a_command_is_whole_when_its_folder_is_an_alias_of_the_chat() {
    let root = std::env::temp_dir().join(format!(
        "troupe-chat-details-alias-{}",
        uuid::Uuid::new_v4()
    ));
    let chat = root.join("chat");
    let alias = root.join("alias");
    std::fs::create_dir_all(chat.join("sub")).unwrap();
    link_dir(&chat, &alias);

    let persistence = crate::acp::SessionPersistence::open(root.join("sessions"))
        .await
        .unwrap();
    persistence
        .register_session(crate::acp::SessionRegistration {
            session_id: SESSION.to_string(),
            runtime_agent_id: Some(AGENT.to_string()),
            cwd: chat.clone(),
            ..Default::default()
        })
        .await
        .unwrap();
    let relay = Arc::new(WsRelaySink::with_persistence(8, persistence.clone()));
    let acp = Arc::new(AcpManager::new(vec![relay.clone()]));
    relay.set_rendezvous(Arc::new(PermissionRendezvous::new(Arc::clone(&acp))));
    let host = Host::from_parts(relay, acp, HistoryMode::Server);
    let mut watcher = host.connect();
    watcher.authenticate().await;
    watch_details(&mut watcher.peer, "w").await;

    let missing = alias.join("gone");
    let mut alias_slash = alias.clone().into_os_string();
    alias_slash.push(std::path::MAIN_SEPARATOR.to_string());
    for (id, cwd, cut) in [
        ("perm-alias", alias.clone(), false),
        (
            "perm-alias-slash",
            std::path::PathBuf::from(alias_slash),
            false,
        ),
        ("perm-sub", alias.join("sub"), true),
        ("perm-parent", root.clone(), true),
        ("perm-missing", missing, true),
    ] {
        let input = json!({ "command": "rm -rf *", "cwd": cwd });
        ask_with(&host, AGENT, id, input);
        watcher.peer.read_for(INSTANT).await;
        let mut ask = run_ask(AGENT, id, "rm -rf *", 1);
        ask["cut"] = json!(cut);
        assert_eq!(details(&watcher.peer), only("ask", ask), "{id}");
        host.relay.release_session_tickets(SESSION, None);
        watcher.peer.read_for(INSTANT).await;
        assert_eq!(details(&watcher.peer), None);
    }
    persistence.shutdown().await.unwrap();
    let _ = std::fs::remove_dir_all(root);
}

/// A symlink on Unix, a junction on Windows: both name the same folder.
fn link_dir(target: &std::path::Path, link: &std::path::Path) {
    #[cfg(unix)]
    std::os::unix::fs::symlink(target, link).unwrap();
    #[cfg(windows)]
    {
        let status = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(link)
            .arg(target)
            .stdout(std::process::Stdio::null())
            .status()
            .unwrap();
        assert!(status.success(), "mklink /J failed");
    }
}

/// An answered question and released tickets come with no session event.
#[tokio::test(start_paused = true)]
async fn an_answered_or_released_request_leaves_at_once() {
    let host = ticket_host();
    let mut watcher = host.connect();
    watcher.authenticate().await;
    watch_details(&mut watcher.peer, "w").await;

    emit(
        &host,
        Some(SESSION),
        "acp:question_request",
        json!({
            "agentId": AGENT, "sessionId": SESSION, "questionId": "q-1",
            "question": "Which plan?", "options": [{ "value": "plan-a", "label": "Plan A" }],
        }),
    );
    watcher.peer.read_for(INSTANT).await;
    let question = json!({
        "kind": "question", "requestId": "q-1", "agentId": AGENT, "tool": null,
        "text": "Which plan?", "cut": false, "options": null, "count": 1,
    });
    assert_eq!(details(&watcher.peer), only("ask", question));
    let answer = json!({ "questionId": "q-1", "values": ["plan-a"] });
    let answered = watcher.request("a", "answer_question", answer).await;
    assert_eq!(answered["ok"], true, "{answered}");
    watcher.peer.read_for(INSTANT).await;
    assert_eq!(details(&watcher.peer), None, "answered");

    ask_to_run(&host, AGENT, "perm-1", "rm -rf dist");
    watcher.peer.read_for(INSTANT).await;
    let first = run_ask(AGENT, "perm-1", "rm -rf dist", 1);
    assert_eq!(details(&watcher.peer), only("ask", first));
    host.relay.release_session_tickets(SESSION, None);
    watcher.peer.read_for(INSTANT).await;
    assert_eq!(details(&watcher.peer), None, "the session ended");

    ask_to_run(&host, "child-1", "perm-2", "bun run build");
    watcher.peer.read_for(INSTANT).await;
    let second = run_ask("child-1", "perm-2", "bun run build", 1);
    assert_eq!(details(&watcher.peer), only("ask", second));
    host.relay
        .release_agent_tickets(&AgentId("child-1".to_string()));
    watcher.peer.read_for(INSTANT).await;
    assert_eq!(details(&watcher.peer), None, "the subagent died");
}

#[tokio::test(start_paused = true)]
async fn a_chat_sends_one_change_a_second_the_newest_but_an_ask_at_once() {
    let host = ticket_host();
    let mut watcher = host.connect();
    watcher.authenticate().await;
    watch_details(&mut watcher.peer, "w").await;
    prompt(&host);
    call(&host, "Step 0");
    watcher.peer.read_for(INSTANT).await;
    for title in ["Step 1", "Step 2", "Step 3"] {
        retitle(&host, title);
        watcher.peer.read_for(INSTANT).await;
    }
    assert_eq!(details(&watcher.peer), step("Step 0"));
    assert_eq!(deltas(&watcher.peer).len(), 1);
    watcher.peer.read_for(A_PACE).await;
    assert_eq!(details(&watcher.peer), step("Step 3"));
    assert_eq!(deltas(&watcher.peer).len(), 2, "one for all three");

    retitle(&host, "Step 4");
    ask_to_run(&host, AGENT, "perm-1", "rm -rf dist");
    watcher.peer.read_for(INSTANT).await;
    let mut both = step("Step 4").expect("details");
    both["ask"] = run_ask(AGENT, "perm-1", "rm -rf dist", 1);
    assert_eq!(details(&watcher.peer), Some(both));
    watcher.peer.read_for(A_PACE).await;
    assert_eq!(
        deltas(&watcher.peer).len(),
        3,
        "the ask took the step along"
    );
}

#[tokio::test(start_paused = true)]
async fn a_failed_turn_says_why() {
    let host = Host::new(|acp, sessions| {
        acp.install_test_agent_with_turns(
            AgentId(AGENT.to_string()),
            sessions,
            vec![FakeTurn::Fail("Usage limit reached.".to_string())],
            false,
        );
    });
    let mut watcher = host.connect();
    watcher.authenticate().await;
    watch_details(&mut watcher.peer, "w").await;
    watcher.send_prompt_request("p1", "turn-1");
    watcher.peer.read_for(A_PACE).await;
    let failure = json!({ "text": "Usage limit reached.", "code": null });
    assert_eq!(details(&watcher.peer), only("failure", failure));

    prompt(&host);
    watcher.peer.read_for(A_PACE).await;
    assert_eq!(details(&watcher.peer), None, "the next turn started");
}

/// An import writes the prompt and the end of each turn as host records.
#[tokio::test(start_paused = true)]
async fn an_imported_chat_says_its_last_line() {
    let host = ticket_host();
    let mut watcher = host.connect();
    watcher.authenticate().await;
    watch_details(&mut watcher.peer, "w").await;

    let turn = json!({ "agentId": AGENT, "sessionId": SESSION, "turnId": "turn-1" });
    let record = |type_: &str| {
        let recorded = host.relay.record_host_event(SESSION, type_, turn.clone());
        recorded.expect("the record");
    };
    record("user_prompt");
    say(&host, "Imported reply.");
    record("prompt_complete");
    watcher.peer.read_for(A_PACE).await;
    let last = only("last", json!({ "text": "Imported reply.", "files": 0 }));
    assert_eq!(details(&watcher.peer), last);
}

#[tokio::test(start_paused = true)]
async fn nothing_is_derived_while_nobody_watches() {
    let host = ticket_host();
    let mut watcher = host.connect();
    watcher.authenticate().await;
    watch_details(&mut watcher.peer, "w1").await;
    assert!(host.relay.chat_details().watched().is_some());
    let left = watcher
        .request("u", "unwatch", json!({ "watch": "chat_details" }))
        .await;
    assert_eq!(left["ok"], true, "{left}");

    prompt(&host);
    call(&host, "Run the tests");
    ask_to_run(&host, AGENT, "perm-1", "rm -rf dist");
    watcher.peer.read_for(A_PACE).await;
    assert_eq!(host.relay.chat_details().watched(), None);
    assert_eq!(frames(&watcher.peer).len(), 1, "only the first state");

    watch_details(&mut watcher.peer, "w2").await;
    let mut now = step("Run the tests").expect("details");
    now["ask"] = run_ask(AGENT, "perm-1", "rm -rf dist", 1);
    assert_eq!(
        details(&watcher.peer),
        Some(now),
        "it starts from the present"
    );
}

#[tokio::test(start_paused = true)]
async fn a_client_of_chat_activity_alone_gets_nothing_new() {
    let host = ticket_host();
    let mut older = host.connect();
    older.authenticate().await;
    let watch = json!({ "watch": "chat_activity" });
    let reply = older.request("w", "watch", watch).await;
    assert_eq!(reply["ok"], true, "{reply}");

    prompt(&host);
    call(&host, "Run the tests");
    ask_to_run(&host, AGENT, "perm-1", "rm -rf dist");
    end_turn(&host);
    older.peer.read_for(A_PACE).await;
    let watches: HashSet<String> = older
        .peer
        .events_of("watch")
        .iter()
        .map(|frame| frame["watch"].as_str().unwrap_or_default().to_string())
        .collect();
    assert_eq!(watches, HashSet::from(["chat_activity".to_string()]));
    assert_eq!(host.relay.chat_details().watched(), None);
}

/// A subagent's request is raised under the chat that shows it. It waits on
/// when the chat's own turn ends.
#[tokio::test(start_paused = true)]
async fn a_subagents_ask_belongs_to_the_chat_and_outlives_its_turn() {
    let host = ticket_host();
    let mut watcher = host.connect();
    watcher.authenticate().await;
    watch_details(&mut watcher.peer, "w").await;
    prompt(&host);
    ask_to_run(&host, "child-1", "perm-1", "rm -rf dist");
    ask_to_run(&host, AGENT, "perm-2", "bun run build");
    say(&host, "The review runs.");
    end_turn(&host);
    watcher.peer.read_for(A_PACE).await;
    let mut now = only("last", json!({ "text": "The review runs.", "files": 0 }));
    now.as_mut().expect("details")["ask"] = run_ask("child-1", "perm-1", "rm -rf dist", 1);
    assert_eq!(details(&watcher.peer), now);
}

#[tokio::test(start_paused = true)]
async fn a_closed_or_deleted_chat_leaves_the_state() {
    for deleted in [false, true] {
        let host = ticket_host();
        let mut watcher = host.connect();
        watcher.authenticate().await;
        watch_details(&mut watcher.peer, "w").await;
        prompt(&host);
        say(&host, "Done.");
        end_turn(&host);
        watcher.peer.read_for(A_PACE).await;
        let last = only("last", json!({ "text": "Done.", "files": 0 }));
        assert_eq!(details(&watcher.peer), last);

        if deleted {
            host.relay.forget_session(SESSION).await;
        } else {
            let closed = json!({ "agentId": AGENT, "sessionId": SESSION, "reason": "closed" });
            emit(&host, Some(SESSION), "acp:session_closed", closed);
        }
        watcher.peer.read_for(A_PACE).await;
        let gone = json!({
            "sessionId": SESSION, "ask": null, "step": null, "failure": null, "last": null
        });
        assert_eq!(
            deltas(&watcher.peer).last(),
            Some(&gone),
            "deleted: {deleted}"
        );
        watch_details(&mut watcher.peer, "w2").await;
        assert_eq!(details(&watcher.peer), None);
    }
}

/// The desktop deletes a chat without answering what its agent still asks.
#[tokio::test(start_paused = true)]
async fn a_deleted_chat_does_not_ask_any_more() {
    let host = ticket_host();
    let mut watcher = host.connect();
    watcher.authenticate().await;
    watch_details(&mut watcher.peer, "w").await;
    ask_to_run(&host, AGENT, "perm-1", "rm -rf dist");
    watcher.peer.read_for(INSTANT).await;
    assert!(details(&watcher.peer).is_some());

    host.relay.forget_chat_activity(SESSION);
    watcher.peer.read_for(INSTANT).await;
    assert_eq!(details(&watcher.peer), None);
    ask_to_run(&host, AGENT, "perm-2", "bun run build");
    watcher.peer.read_for(A_PACE).await;
    assert_eq!(details(&watcher.peer), None);
}

/// Events of one chat come from several threads: its agent's and those of
/// the subagents shown in it.
#[tokio::test]
async fn text_is_not_lost_when_a_subagent_reports_at_the_same_time() {
    let host = ticket_host();
    prompt(&host);
    std::thread::scope(|scope| {
        for _ in 0..3 {
            scope.spawn(|| {
                for _ in 0..500 {
                    let content = json!({ "type": "text", "text": "child" });
                    let chunk = json!({
                        "agentId": "child-1", "sessionId": SESSION, "role": "agent",
                        "content": content, "parentToolCallId": "t1",
                    });
                    emit(&host, Some(SESSION), "acp:message_chunk", chunk);
                }
            });
        }
        for _ in 0..120 {
            say(&host, "x");
        }
    });
    end_turn(&host);
    let mut watcher = host.connect();
    watcher.authenticate().await;
    watch_details(&mut watcher.peer, "w").await;
    let last = json!({ "text": "x".repeat(120), "files": 0 });
    assert_eq!(details(&watcher.peer), only("last", last));
}
