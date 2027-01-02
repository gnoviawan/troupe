use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use serde_json::json;
use tokio::sync::{mpsc, oneshot};

use super::*;

fn request(type_: &str, payload: serde_json::Value) -> WsRequest {
    WsRequest {
        id: "r".to_string(),
        type_: type_.to_string(),
        payload,
        command_id: None,
    }
}

#[test]
fn ssh_session_requests_never_share_a_key_with_an_acp_session() {
    let key = |type_, payload| entity_key(&request(type_, payload));
    for type_ in ["ssh_session_cancel", "ssh_session_close", "ssh_session_respond_host_key"] {
        assert_eq!(
            key(type_, json!({"sessionId": "same"})).as_deref(),
            Some("ssh-session:same"),
            "{type_}"
        );
    }
    assert_ne!(
        key("ssh_session_close", json!({"sessionId": "same"})),
        key("close_session", json!({"sessionId": "same"})),
    );
}

#[test]
fn what_waits_for_an_app_or_a_chat_does_not_queue_with_crew_changes() {
    let key = |type_| entity_key(&request(type_, json!({"memberId": "ana"})));
    for type_ in [
        "crew_app_checks",
        "crew_app_sample",
        "crew_page_try",
        "crew_member_memory_tidy",
        "crew_page_look",
        "crew_look_save",
        "crew_idea_start",
    ] {
        assert_eq!(key(type_), None, "{type_}");
    }
    for type_ in [
        "crew_set_paused",
        "crew_initiative_set",
        "crew_idea_answer",
        "crew_routine_cancel_run",
        "crew_routine_save",
        "crew_list",
    ] {
        assert_eq!(key(type_).as_deref(), Some("crew"), "{type_}");
    }
}

/// Asking the messenger may take a minute, and "Disconnect" comes after the
/// "Connect" that was pressed before it.
#[test]
fn the_messenger_has_a_queue_of_its_own() {
    for type_ in [
        "crew_messenger_connect",
        "crew_messenger_set",
        "crew_messenger_disconnect",
    ] {
        let key = entity_key(&request(type_, json!({"kind": "telegram"})));
        assert_eq!(key.as_deref(), Some("crew_messenger"), "{type_}");
    }
}

/// The system may ask a person first whether Troupe may open the folder.
#[test]
fn the_folders_of_members_have_a_queue_of_their_own() {
    for type_ in ["crew_folder_add", "crew_folder_remove"] {
        let key = entity_key(&request(type_, json!({"memberId": "ana"})));
        assert_eq!(key.as_deref(), Some("crew_folders"), "{type_}");
    }
}

#[test]
fn browser_tab_requests_key_by_tab_with_input_on_its_own_queue() {
    let key = |type_, payload| entity_key(&request(type_, payload));
    let ids = json!({"tabId": "t1", "projectId": "p", "sessionId": "s"});
    for type_ in [
        "browser_tab_input",
        "browser_tab_clipboard",
        "browser_tab_find",
    ] {
        assert_eq!(
            key(type_, ids.clone()).as_deref(),
            Some("browser-input:t1"),
            "{type_} keeps its order with keys and clicks"
        );
    }
    for type_ in [
        "browser_tab_annotation_outbox",
        "browser_tab_annotation_cmd",
        "browser_tab_screenshot",
        "browser_tab_dialog",
        "browser_tab_file_chooser",
        "browser_tab_navigate",
        "browser_tab_resize",
        "browser_tab_close",
        "browser_tab_attach",
    ] {
        assert_eq!(
            key(type_, ids.clone()).as_deref(),
            Some("browser-tab:t1"),
            "{type_}"
        );
    }
    assert_eq!(
        key(
            "browser_tab_input",
            json!({"tabId": "t2", "sessionId": "s"})
        )
        .as_deref(),
        Some("browser-input:t2"),
        "each tab has its own input queue"
    );
    assert_eq!(
        key(
            "browser_tab_open",
            json!({"projectId": "p", "sessionId": "s", "url": "u"})
        )
        .as_deref(),
        Some("session:s"),
        "a tab not yet open keeps its chat's key"
    );
    assert_eq!(
        key("browser_tab_input", json!({"tabId": "", "sessionId": "s"})).as_deref(),
        Some("session:s"),
        "an empty tab id names no tab"
    );
}

#[test]
fn entity_keys_name_the_first_entity_and_never_collide_across_kinds() {
    let key = |type_, payload| entity_key(&request(type_, payload));
    assert_eq!(
        key("send_prompt", json!({"agentId": "a", "sessionId": "s"})).as_deref(),
        Some("session:s"),
        "a session request is keyed by the session even though it names the agent"
    );
    assert_eq!(
        key("cancel_prompt", json!({"agentId": "a", "sessionId": "s"})),
        key("send_prompt", json!({"agentId": "a", "sessionId": "s", "text": "x"})),
    );
    assert_eq!(key("install_acp_agent", json!({"agentId": "a"})).as_deref(), Some("agent:a"));
    assert_eq!(
        key("watch", json!({"watch": "fs", "scope": "p"})).as_deref(),
        Some("watch:fs:p")
    );
    assert_eq!(
        key("watch", json!({"watch": "projects"})),
        key("unwatch", json!({"watch": "projects", "scope": ""})),
        "an unwatch queues behind the watch it follows"
    );
    assert_ne!(
        key("watch", json!({"watch": "projects"})),
        key("watch", json!({"watch": "agents"})),
    );
    assert_eq!(key("add_project", json!({"id": "p", "name": "n"})).as_deref(), Some("project:p"));
    assert_eq!(key("store_write", json!({"key": "k", "value": 1})).as_deref(), Some("store:k"));
    assert_eq!(key("terminal_x", json!({"terminalId": "t"})).as_deref(), Some("terminal:t"));
    assert_ne!(
        key("close_session", json!({"sessionId": "same"})),
        key("kill_agent", json!({"agentId": "same"})),
        "an agent and a session sharing an id are different entities"
    );
    for answer in ["respond_permission", "answer_question", "respond_elicitation"] {
        assert_eq!(
            key(answer, json!({"agentId": "a", "requestId": "r", "questionId": "q"})),
            None,
            "{answer} must not queue behind a long handler on its agent"
        );
    }
    assert_eq!(
        key("start_claude_link_login", json!({"accountId": "ab12"})).as_deref(),
        Some("claude_login:ab12")
    );
    assert_eq!(
        key("cancel_claude_login", json!({"accountId": "ab12"})),
        key("start_claude_link_login", json!({"accountId": "ab12"})),
        "a cancel queues behind the sign-in start it follows"
    );
    assert_eq!(
        key("finish_claude_link_login", json!({"accountId": "ab12", "code": "c"})),
        None,
        "a code never holds up a cancel"
    );
    assert_eq!(
        key("subagent_settings_set", json!({"maxRunning": 2})),
        key("subagent_settings_get", json!({})),
        "settings reads and writes run in arrival order"
    );
    assert_eq!(key("subagent_settings_get", json!({})).as_deref(), Some("subagent_settings"));
    assert_eq!(key("ping", json!({})), None);
    assert_eq!(key("list_agents", json!({})), None);
    assert_eq!(key("subscribe", json!({"sessionId": ""})), None, "an empty id names nothing");
}

#[tokio::test]
async fn same_key_jobs_run_in_arrival_order_even_when_the_first_is_slow() {
    let exec = KeyedExecutor::new(CancellationToken::new());
    let (done_tx, mut done_rx) = mpsc::unbounded_channel();
    for (index, delay_ms) in [(0, 40u64), (1, 0), (2, 0)] {
        let done = done_tx.clone();
        exec.submit(Some("session:s".to_string()), async move {
            tokio::time::sleep(Duration::from_millis(delay_ms)).await;
            let _ = done.send(index);
        })
        .expect("accepted");
    }
    let mut order = Vec::new();
    for _ in 0..3 {
        order.push(done_rx.recv().await.expect("job ran"));
    }
    assert_eq!(order, vec![0, 1, 2], "later jobs on one entity wait for earlier ones");
}

#[tokio::test]
async fn a_cancel_sent_while_the_sign_in_starts_runs_once_the_start_is_done() {
    let exec = KeyedExecutor::new(CancellationToken::new());
    let (done_tx, mut done_rx) = mpsc::unbounded_channel();
    let start = request("start_claude_link_login", json!({"accountId": "ab12"}));
    let cancel = request("cancel_claude_login", json!({"accountId": "ab12"}));
    let started = done_tx.clone();
    exec.submit(entity_key(&start), async move {
        // The Claude CLI takes a moment to print the sign-in link.
        tokio::time::sleep(Duration::from_millis(40)).await;
        let _ = started.send("start");
    })
    .expect("accepted");
    exec.submit(entity_key(&cancel), async move {
        let _ = done_tx.send("cancel");
    })
    .expect("accepted");
    let order = [done_rx.recv().await.unwrap(), done_rx.recv().await.unwrap()];
    assert_eq!(order, ["start", "cancel"]);
}

#[tokio::test]
async fn a_blocked_entity_does_not_hold_up_other_entities_or_keyless_jobs() {
    let exec = KeyedExecutor::new(CancellationToken::new());
    let (release, gate) = oneshot::channel::<()>();
    let (done_tx, mut done_rx) = mpsc::unbounded_channel();
    let slow_done = done_tx.clone();
    exec.submit(Some("agent:a".to_string()), async move {
        let _ = gate.await;
        let _ = slow_done.send("slow");
    })
    .expect("accepted");
    let queued_done = done_tx.clone();
    exec.submit(Some("agent:a".to_string()), async move {
        let _ = queued_done.send("queued behind slow");
    })
    .expect("accepted");
    for (key, label) in [(Some("session:s".to_string()), "other entity"), (None, "keyless")] {
        let done = done_tx.clone();
        exec.submit(key, async move {
            let _ = done.send(label);
        })
        .expect("accepted");
    }
    let mut seen = vec![done_rx.recv().await.unwrap(), done_rx.recv().await.unwrap()];
    seen.sort_unstable();
    assert_eq!(seen, vec!["keyless", "other entity"]);
    assert!(done_rx.try_recv().is_err(), "the same-entity job stays blocked");

    release.send(()).expect("slow job still waiting");
    assert_eq!(done_rx.recv().await, Some("slow"));
    assert_eq!(done_rx.recv().await, Some("queued behind slow"));
}

#[tokio::test]
async fn a_panicking_job_closes_the_connection_but_the_queue_keeps_draining() {
    let fault = CancellationToken::new();
    let exec = KeyedExecutor::new(fault.clone());
    let (done_tx, done_rx) = oneshot::channel();
    exec.submit(Some("session:s".to_string()), async { panic!("handler bug") })
        .expect("accepted");
    exec.submit(Some("session:s".to_string()), async move {
        let _ = done_tx.send(());
    })
    .expect("accepted");
    done_rx.await.expect("the job queued behind the panic still ran");
    assert!(fault.is_cancelled(), "a handler panic must close the connection");
}

#[tokio::test]
async fn submissions_beyond_the_inflight_cap_are_refused_until_jobs_finish() {
    let exec = KeyedExecutor::new(CancellationToken::new());
    let (release, _) = tokio::sync::broadcast::channel::<()>(1);
    for _ in 0..MAX_INFLIGHT_REQUESTS {
        let mut gate = release.subscribe();
        exec.submit(None, async move {
            let _ = gate.recv().await;
        })
        .expect("under the cap");
    }
    assert_eq!(exec.inflight(), MAX_INFLIGHT_REQUESTS);
    assert_eq!(exec.submit(None, async {}), Err(Saturated));
    release.send(()).expect("jobs are waiting");
    tokio::time::timeout(Duration::from_secs(5), async {
        while exec.inflight() > 0 {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("jobs finish");
    assert!(exec.submit(None, async {}).is_ok(), "room again once jobs finished");
}

#[tokio::test]
async fn dropping_the_executor_aborts_running_jobs() {
    static DROPPED: AtomicUsize = AtomicUsize::new(0);
    struct Guard;
    impl Drop for Guard {
        fn drop(&mut self) {
            DROPPED.fetch_add(1, Ordering::SeqCst);
        }
    }
    let exec = KeyedExecutor::new(CancellationToken::new());
    let (entered_tx, entered_rx) = oneshot::channel();
    exec.submit(Some("session:s".to_string()), async move {
        let _guard = Guard;
        let _ = entered_tx.send(());
        std::future::pending::<()>().await;
    })
    .expect("accepted");
    entered_rx.await.expect("job started");
    drop(exec);
    tokio::time::timeout(Duration::from_secs(5), async {
        while DROPPED.load(Ordering::SeqCst) == 0 {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("the job's future was dropped with its connection");
}

#[tokio::test]
async fn shutdown_returns_only_after_aborted_jobs_have_unwound() {
    let exec = KeyedExecutor::new(CancellationToken::new());
    let unwound = Arc::new(std::sync::atomic::AtomicBool::new(false));
    struct Guard(Arc<std::sync::atomic::AtomicBool>);
    impl Drop for Guard {
        fn drop(&mut self) {
            self.0.store(true, Ordering::SeqCst);
        }
    }
    let (entered_tx, entered_rx) = oneshot::channel();
    let guard = Guard(Arc::clone(&unwound));
    exec.submit(Some("session:s".to_string()), async move {
        let _guard = guard;
        let _ = entered_tx.send(());
        std::future::pending::<()>().await;
    })
    .expect("accepted");
    entered_rx.await.expect("job started");

    exec.shutdown().await;
    assert!(
        unwound.load(Ordering::SeqCst),
        "shutdown returned while a job could still touch connection state"
    );
}

#[test]
fn what_ends_a_sign_in_does_not_queue_behind_it() {
    let key = |type_, payload| entity_key(&request(type_, payload));
    assert_eq!(
        key("authenticate_agent", json!({"agentId": "a"})).as_deref(),
        Some("agent:a")
    );
    assert_eq!(
        key("acp_deliver_auth_redirect", json!({"agentId": "a", "url": "code"})),
        None
    );
    assert_eq!(
        key("kill_agent", json!({"agentId": "a", "cancelSignIn": true})),
        None
    );
    assert_eq!(
        key("kill_agent", json!({"agentId": "a", "cancelSignIn": false})).as_deref(),
        Some("agent:a")
    );
}
