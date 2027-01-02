use super::*;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_held_question_wakes_the_parent_once() {
    let (held, release, entered) = hold_turn();
    let h = WakeHarness::with_turns(vec![held]);
    let server = crate::acp::host_mcp::parent::HostPlanServer::start(vec![], None);
    server.set_orchestrator(Arc::clone(&h.engine));

    let run = h.seed_run("Asker", "Codex", None, WakeHarness::shared_workspace());
    let child_agent = format!("agent-child-{}", run.as_str());
    let child_session = format!("child-sess-{}", run.as_str());
    let (port, token, provisional) = server.register_session(&child_agent);
    server.bind_session(&token, &child_session);
    server.begin_turn(&child_agent, &child_session);
    server.set_ask_limit_for_tests(&child_agent, Duration::from_millis(20));

    let user_turn = h.start_user_prompt("user-turn-held", "work").await;
    entered.await.expect("parent turn active");

    let ask = || send_host_frame(port, ask_frame(&token, &provisional, "Ship it?"));
    assert!(ask().await.contains("still_waiting"));
    let ids = server.open_ask_ids();
    assert_eq!(ids.len(), 1);
    assert!(ask().await.contains("still_waiting"));
    assert_eq!(server.open_ask_ids(), ids);
    assert_eq!(h.engine.wake.pending_count(CHAT), 1);

    assert!(server
        .answer_ask_for_session(&child_session, &ids[0], vec!["Yes".into()])
        .is_some());
    assert_eq!(h.engine.wake.pending_count(CHAT), 0);
    assert!(ask().await.contains("\"answers\":[\"Yes\"]"));

    let _ = release.send(());
    user_turn.await.expect("join").expect("turn ok");
}
