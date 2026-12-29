use super::*;
use crate::acp::session_persistence::PersistedSessionStatus;

fn entry(id: &str, project: Option<&str>, last_activity_at: u64) -> SessionIndexEntry {
    SessionIndexEntry {
        storage_key: format!("key-{id}"),
        session_id: id.to_string(),
        stable_agent_namespace: None,
        runtime_agent_id: None,
        project_id: project.map(str::to_string),
        cwd: "/w".into(),
        title: None,
        title_source: None,
        created_at: last_activity_at,
        last_activity_at,
        status: PersistedSessionStatus::Closed,
        message_count: 0,
        tool_count: 0,
        last_seq: 0,
        discovered: false,
        resume_eligible: false,
        worktree_path: None,
        worktree_branch: None,
        model_id: None,
        model_name: None,
        log_epoch: None,
        continued_from: None,
        kind: SessionKind::Project,
        quick_chat_id: None,
        started_by: None,
    }
}

fn with_agent(mut entry: SessionIndexEntry, namespace: &str) -> SessionIndexEntry {
    entry.stable_agent_namespace = Some(namespace.to_string());
    entry
}

#[test]
fn a_chat_with_no_live_agent_is_stopped_whatever_else_is_set() {
    assert_eq!(derive_status(false, true, true), ThreadStatus::Stopped);
    assert_eq!(derive_status(false, false, false), ThreadStatus::Stopped);
}

#[test]
fn a_pending_request_wins_over_a_running_turn() {
    assert_eq!(derive_status(true, true, true), ThreadStatus::NeedsYou);
    assert_eq!(derive_status(true, false, true), ThreadStatus::NeedsYou);
}

#[test]
fn a_live_chat_is_working_while_busy_and_idle_otherwise() {
    assert_eq!(derive_status(true, true, false), ThreadStatus::Working);
    assert_eq!(derive_status(true, false, false), ThreadStatus::Idle);
}

#[test]
fn the_default_agent_is_the_one_of_the_projects_newest_chat() {
    let entries = vec![
        with_agent(entry("a", Some("p1"), 10), "config:claude"),
        with_agent(entry("b", Some("p1"), 30), "config:codex"),
        with_agent(entry("c", Some("p2"), 50), "config:gemini"),
    ];
    assert_eq!(default_agent(&entries, "p1").as_deref(), Some("codex"));
    assert_eq!(default_agent(&entries, "p2").as_deref(), Some("gemini"));
}

#[test]
fn there_is_no_default_agent_without_a_saved_config_or_a_chat() {
    let entries = vec![with_agent(entry("a", Some("p1"), 10), "discovered:claude")];
    assert_eq!(default_agent(&entries, "p1"), None);
    assert_eq!(default_agent(&entries, "p2"), None);
    assert_eq!(default_agent(&[entry("b", Some("p3"), 1)], "p3"), None);
}

#[test]
fn a_newer_chat_without_a_saved_config_does_not_hide_an_older_one_with_it() {
    let entries = vec![
        with_agent(entry("a", Some("p1"), 10), "config:claude"),
        with_agent(entry("b", Some("p1"), 30), "discovered:codex"),
    ];
    assert_eq!(default_agent(&entries, "p1").as_deref(), Some("claude"));
}

#[test]
fn listing_keeps_project_chats_newest_first_and_drops_quick_and_worker_chats() {
    let mut quick = entry("quick", Some("p1"), 90);
    quick.kind = SessionKind::Quick;
    let mut worker = entry("worker", Some("p1"), 80);
    worker.started_by = Some("parent".into());
    let entries = vec![
        entry("old", Some("p1"), 10),
        quick,
        worker,
        entry("new", Some("p1"), 40),
        entry("other", Some("p2"), 70),
    ];
    let ids = |listed: Vec<SessionIndexEntry>| {
        listed.into_iter().map(|e| e.session_id).collect::<Vec<_>>()
    };
    assert_eq!(
        ids(listable(entries.clone(), Some("p1"), 10)),
        ["new", "old"]
    );
    assert_eq!(
        ids(listable(entries.clone(), None, 10)),
        ["other", "new", "old"]
    );
    assert_eq!(ids(listable(entries, None, 2)), ["other", "new"]);
}

#[test]
fn a_summary_keeps_short_text_and_cuts_long_text_on_a_character_boundary() {
    assert_eq!(summarize("  done  ", 10), "done");
    assert_eq!(summarize("ünïcödé text here", 8), "ünïcödé…");
    assert_eq!(summarize("one two three", 4), "one…");
    assert!(
        summarize(&"x".repeat(700), 600).chars().count() <= 600,
        "the ellipsis counts"
    );
}

#[test]
fn every_error_has_a_stable_code_and_a_next_step() {
    let errors = [
        ThreadControlError::Unavailable,
        ThreadControlError::UnknownProject("p".into()),
        ThreadControlError::ProjectBusy("p".into()),
        ThreadControlError::NoAgent("p".into()),
        ThreadControlError::UnknownAgent("a".into()),
        ThreadControlError::EmptyPrompt,
        ThreadControlError::TooManyRunning,
        ThreadControlError::UnknownThread("t".into()),
        ThreadControlError::Busy("t".into()),
        ThreadControlError::Stopped("t".into()),
        ThreadControlError::ReopenFailed("t".into(), "authentication required".into()),
        ThreadControlError::UnknownApproval("r".into()),
        ThreadControlError::ApprovalOption("o".into()),
        ThreadControlError::AnswerInTroupe("r".into()),
        ThreadControlError::Paused(crate::crew::PausedTurn::Member { member: "m".into() }),
        ThreadControlError::Failed("boom".into()),
    ];
    let codes: HashSet<_> = errors.iter().map(ThreadControlError::code).collect();
    assert_eq!(codes.len(), errors.len());
    for error in &errors {
        assert!(!error.message().is_empty());
    }
    assert!(ThreadControlError::UnknownProject("p".into())
        .message()
        .contains("list_projects"));
    assert!(ThreadControlError::UnknownAgent("a".into())
        .message()
        .contains("list_agents"));
}

#[test]
fn status_serializes_snake_case_for_the_wire() {
    assert_eq!(
        serde_json::to_value(ThreadStatus::NeedsYou).unwrap(),
        "needs_you"
    );
    assert_eq!(
        serde_json::to_value(ThreadStatus::Working).unwrap(),
        "working"
    );
}

#[test]
fn projects_come_from_the_registry_without_archived_ones() {
    use crate::web::project_registry::ProjectSummary;
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let relay = Arc::new(WsRelaySink::new());
    let acp = Arc::new(AcpManager::new(vec![]));
    let control = ThreadControl::new(&acp, &relay, runtime.handle());
    let registry = Arc::new(ProjectRegistry::new());
    registry.set(
        vec![
            ProjectSummary {
                id: "p1".into(),
                name: "Troupe".into(),
                color: "blue".into(),
                path: Some("/work/troupe".into()),
                is_archived: false,
                is_default: true,
            },
            ProjectSummary {
                id: "p2".into(),
                name: "Old".into(),
                color: "gray".into(),
                path: Some("/work/old".into()),
                is_archived: true,
                is_default: false,
            },
        ],
        Some("p1".into()),
    );
    control.set_registry_for_test(registry);
    assert_eq!(
        control.list_projects(),
        vec![ProjectInfo {
            project_id: "p1".into(),
            name: "Troupe".into(),
            path: Some("/work/troupe".into()),
            is_default: true,
        }]
    );
}

#[test]
fn starts_in_flight_count_against_the_running_cap_and_free_their_place_when_done() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let relay = Arc::new(WsRelaySink::new());
    let acp = Arc::new(AcpManager::new(vec![]));
    let control = ThreadControl::new(&acp, &relay, runtime.handle());
    runtime.block_on(async {
        let mut held = Vec::new();
        for _ in 0..MAX_RUNNING_THREADS {
            held.push(
                control
                    .reserve_running(&acp)
                    .await
                    .expect("a place is free"),
            );
        }
        assert!(matches!(
            control.reserve_running(&acp).await,
            Err(ThreadControlError::TooManyRunning)
        ));
        held.pop();
        assert!(
            control.reserve_running(&acp).await.is_ok(),
            "a finished start frees its place"
        );
    });
}

#[test]
fn an_approval_carries_its_title_and_options_from_the_request() {
    let request = serde_json::json!({
        "requestId": "perm-1",
        "sessionId": "s",
        "toolCall": {"title": "Run bun test", "kind": "execute"},
        "options": [
            {"optionId": "allow", "name": "Allow", "kind": "allow_once"},
            {"optionId": "deny", "name": "Deny", "kind": "reject_once"},
            {"name": "no id"}
        ]
    });
    assert_eq!(
        approval_from_request(&request),
        Some(Approval {
            request_id: "perm-1".into(),
            title: Some("Run bun test".into()),
            options: vec![
                ApprovalOption {
                    option_id: "allow".into(),
                    name: "Allow".into(),
                    kind: Some("allow_once".into()),
                },
                ApprovalOption {
                    option_id: "deny".into(),
                    name: "Deny".into(),
                    kind: Some("reject_once".into()),
                },
            ],
        })
    );
    assert_eq!(
        approval_from_request(&serde_json::json!({"options": []})),
        None,
        "no requestId, no approval"
    );
    let empty = approval_from_request(&serde_json::json!({"requestId": "r2", "options": []}))
        .expect("a request with no options is still listed");
    assert!(empty.options.is_empty());
}

#[test]
fn a_started_chat_keeps_the_projects_own_mcp_servers_and_adds_the_hosts() {
    let server = |name: &str, command: &str| -> agent_client_protocol::schema::v1::McpServer {
        serde_json::from_value(serde_json::json!({
            "name": name, "command": command, "args": [], "env": []
        }))
        .expect("an stdio MCP server")
    };
    let merged = super::merge_servers(
        vec![server("github", "project-github")],
        vec![
            server("github", "host-github"),
            server("linear", "host-linear"),
        ],
    );
    let names: Vec<String> = merged
        .iter()
        .map(|s| {
            serde_json::to_value(s).unwrap()["name"]
                .as_str()
                .unwrap()
                .to_string()
        })
        .collect();
    assert_eq!(names, ["github", "linear"]);
    assert_eq!(
        serde_json::to_value(&merged[0]).unwrap()["command"],
        "project-github"
    );
}

/// Another program knows the title of a request and not what its card shows.
#[tokio::test]
async fn a_yes_that_takes_the_card_is_not_given_from_outside() {
    use crate::crew::check::Found;
    use crate::crew::requests::ApprovalRequest;
    use crate::web::permissions::PermissionRendezvous;
    use crate::web::sink::WsRelaySink;

    let store = crate::crew::installed_for_test();
    let options = serde_json::json!([
        {"optionId": "yes", "kind": "allow_once"},
        {"optionId": "no", "kind": "reject_once"},
    ]);
    for id in ["outside-strange", "outside-picture"] {
        store
            .upsert_member(crate::crew::test_member(id), None)
            .unwrap();
        let relay = Arc::new(WsRelaySink::new());
        let acp = Arc::new(AcpManager::new(vec![relay.clone()]));
        let got = acp.install_approval_test_agent(AgentId(id.into()), id);
        let rendezvous = Arc::new(PermissionRendezvous::new(Arc::clone(&acp)));
        relay.set_rendezvous(Arc::clone(&rendezvous));
        let mut request: ApprovalRequest = serde_json::from_value(serde_json::json!({
            "requestId": id, "agentId": id, "sessionId": id, "memberId": id, "createdAt": 1,
            "toolCallId": "call", "title": "Post", "toolName": "mcp__facebook__create_post",
            "options": options, "preview": "", "state": "pending",
        }))
        .unwrap();
        if id == "outside-strange" {
            request.found = Found::unread();
        } else {
            let address = serde_json::json!({"image": "https://kopiarunika.example/weekend.png"});
            store.name_files(&mut request, Some(&address));
        }
        store.requests.insert(request).unwrap();
        rendezvous.register_event(&serde_json::json!({
            "requestId": id, "agentId": id, "sessionId": id,
            "toolCall": {"toolCallId": "call"}, "options": options,
        }));

        let control = ThreadControl::for_test(&acp, &relay, &tokio::runtime::Handle::current());
        let yes = control.respond_approval(id.into(), "yes".into()).await;
        assert!(
            matches!(yes, Err(ThreadControlError::AnswerInTroupe(_))),
            "{id}"
        );
        assert!(got.lock().is_empty(), "{id}");
        let no = control.respond_approval(id.into(), "no".into()).await;
        assert!(no.is_ok(), "{id}");
    }
}

#[test]
fn respond_approval_clears_needs_you_and_notifies_subscribed_clients() {
    use crate::web::permissions::{PermissionRendezvous, RespondError};
    use crate::web::sink::{AcpEvent, ClientId, EventSink, StreamItem, WsRelaySink};
    use tokio_util::sync::CancellationToken;

    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let relay = Arc::new(WsRelaySink::new());
    let acp = Arc::new(AcpManager::new(vec![relay.clone()]));
    let rendezvous = Arc::new(PermissionRendezvous::new(Arc::clone(&acp)));
    relay.set_rendezvous(Arc::clone(&rendezvous));
    let control = ThreadControl::for_test(&acp, &relay, runtime.handle());

    let sid = "sess-m1";
    relay.seed_session_for_test(sid);
    relay.emit(&AcpEvent {
        sid: Some(sid.to_string()),
        type_: "acp:user_prompt",
        payload: serde_json::json!({
            "agentId": "agent-1",
            "sessionId": sid,
            "text": "run tests"
        }),
    });
    relay.emit(&AcpEvent {
        sid: Some(sid.to_string()),
        type_: "acp:permission_request",
        payload: serde_json::json!({
            "agentId": "agent-1",
            "sessionId": sid,
            "requestId": "perm-m1",
            "toolCall": {"toolCallId": "tc-1", "title": "Run the e2e tool"},
            "options": [
                {"optionId": "allow", "name": "Allow", "kind": "allow_once"},
                {"optionId": "reject", "name": "Reject", "kind": "reject_once"}
            ]
        }),
    });

    assert!(relay.chat_activity().get(sid).needs_you);
    assert_eq!(rendezvous.pending_requests(sid).len(), 1);

    runtime.block_on(async {
        let cancel = CancellationToken::new();
        let (_client_id, mut stream, _replay, _head) =
            relay.subscribe(sid, None, None, &cancel).await;

        control
            .respond_approval_by(
                "perm-m1".to_string(),
                "allow".to_string(),
                Some("my-agent".to_string()),
            )
            .await
            .expect("MCP respond_approval succeeds");

        assert!(
            rendezvous.pending_requests(sid).is_empty(),
            "pending approvals must be empty after MCP answer"
        );
        assert!(
            !relay.chat_activity().get(sid).needs_you,
            "chat activity must leave needs_you immediately after MCP answer"
        );
        assert!(
            relay.chat_activity().get(sid).busy,
            "chat activity stays busy while the turn runs"
        );

        let cleared = match stream.try_recv() {
            Ok(StreamItem::Event(event)) => Some(event),
            _ => None,
        }
        .expect("subscribed UI client must receive a live permission_resolved event");
        assert_eq!(cleared.type_, "permission_resolved");
        assert_eq!(cleared.payload["requestId"], "perm-m1");
        assert_eq!(cleared.payload["sessionId"], sid);
        assert_eq!(cleared.payload["answeredBy"], "my-agent");

        let late = rendezvous
            .try_respond(ClientId::new(), "perm-m1", Some("reject"))
            .await;
        assert_eq!(
            late,
            Err(RespondError::AlreadyResolved),
            "late UI click on an already-answered request must not succeed"
        );
        assert_eq!(
            rendezvous.resolved_by("perm-m1").as_deref(),
            Some("my-agent"),
            "tombstone remembers who answered for late-click feedback"
        );
    });
}

#[test]
fn a_paused_crew_member_keeps_its_own_code_on_thread_control() {
    let chat = SessionId("chat-paused".to_string());
    let paused = crate::crew::PausedTurn::Crew {
        member: "ana".into(),
        until: 2_000,
    };
    let error = turn_refusal(
        &chat,
        crate::web::prompt_turn::PromptTurnError::Paused(paused.clone()),
    );
    assert_eq!(error, ThreadControlError::Paused(paused));
    assert_eq!(error.code(), "CREW_PAUSED");
    assert!(
        error.message().contains("crew member ana"),
        "{}",
        error.message()
    );
}

/// What an agent sends there would have no turn in the group.
#[tokio::test]
async fn nobody_sends_to_the_chat_a_member_has_for_a_group() {
    use crate::acp::session_persistence::{SessionPersistence, SessionRegistration};

    let dir = tempfile::tempdir().unwrap();
    let chat = "thread-control-raka-shop";
    crate::crew::place::test_place_chat("thread-control-raka", chat);
    let saved = SessionPersistence::open(dir.path().join("sessions"));
    let saved = saved.await.unwrap();
    let registration = SessionRegistration {
        session_id: chat.to_string(),
        cwd: dir.path().to_path_buf(),
        ..Default::default()
    };
    saved.register_session(registration).await.unwrap();
    let relay = Arc::new(WsRelaySink::new());
    let acp = Arc::new(AcpManager::with_persistence(vec![], Arc::clone(&saved)));
    let runtime = tokio::runtime::Handle::current();
    let control = Arc::new(ThreadControl::new(&acp, &relay, &runtime));
    let refused = control.send(chat.to_string(), "Hi".to_string()).await;
    let refused = refused.unwrap_err().message();
    assert!(refused.contains("Write in the group"), "{refused}");
    assert_eq!(saved.last_seq(chat).unwrap(), 0);
}
