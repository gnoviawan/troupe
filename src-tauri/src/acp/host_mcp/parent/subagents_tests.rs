#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The `subagent_*` parent arm's wire mapping: every engine refusal has its
//! contract code, runs serialize to the documented JSON, and inputs parse
//! with the documented casing. The engine itself is covered by
//! `orchestrator::engine_tests`.

use super::*;
use crate::acp::orchestrator::{SubagentApprovals, SubagentProfile};
use crate::acp::subagents::{SubagentUsage, SubagentWorkspace};

#[test]
fn every_start_refusal_has_its_contract_code() {
    let cases = [
        (StartError::Disabled, "disabled"),
        (
            StartError::UnknownAgent {
                agent: "x".into(),
                allowed: vec!["codex".into()],
            },
            "unknown_agent",
        ),
        (StartError::AgentNotAllowed("x".into()), "agent_not_allowed"),
        (StartError::Capacity { max: 4 }, "capacity"),
        (StartError::Depth { max: 2 }, "depth"),
        (StartError::InvalidInput("task"), "invalid_input"),
        (
            StartError::WorkspaceUnavailable("w".into()),
            "workspace_failed",
        ),
        (StartError::SpawnFailed("s".into()), "spawn_failed"),
        (StartError::CallerStopped, "stopped"),
    ];
    for (error, code) in cases {
        let reply = start_refusal(&error);
        assert!(!reply.ok);
        assert_eq!(reply.code.as_deref(), Some(code));
        assert_eq!(reply.result.as_ref().unwrap()["code"], code);
        assert_eq!(reply.result.as_ref().unwrap()["message"], error.to_string());
    }
}

#[test]
fn every_send_refusal_has_its_contract_code() {
    let cases = [
        (SendError::NotFound, "not_found"),
        (SendError::InvalidInput("message"), "invalid_input"),
        (SendError::Disabled, "disabled"),
        (SendError::UnknownAgent("x".into()), "unknown_agent"),
        (SendError::AgentNotAllowed("x".into()), "agent_not_allowed"),
        (SendError::Capacity { max: 4 }, "capacity"),
        (SendError::Busy("busy"), "busy"),
        (SendError::NotResumable("failed"), "not_resumable"),
        (
            SendError::SessionUnloadable("not supported".into()),
            "session_unloadable",
        ),
        (SendError::SpawnFailed("boom".into()), "spawn_failed"),
    ];
    for (error, code) in cases {
        let reply = send_refusal(&error);
        assert!(!reply.ok);
        assert_eq!(reply.code.as_deref(), Some(code));
        assert_eq!(reply.result.as_ref().unwrap()["code"], code);
        assert_eq!(reply.result.as_ref().unwrap()["message"], error.to_string());
    }
}

#[test]
fn subagent_send_schema_and_input_match_contract() {
    let schema = serde_json::to_value(rmcp::schemars::schema_for!(SubagentSendInput)).unwrap();
    assert_eq!(schema["properties"]["message"]["minLength"], 1);
    assert_eq!(schema["properties"]["message"]["maxLength"], 8000);
    let mut props: Vec<&str> = schema["properties"]
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    props.sort_unstable();
    assert_eq!(props, ["interrupt", "message", "subagentId"]);

    let parsed: SubagentSendInput = parse(Some(json!({
        "subagentId": "sub-1",
        "message": "fix the lint",
        "interrupt": true,
    })))
    .expect("send input parses");
    assert_eq!(parsed.subagent_id, "sub-1");
    assert_eq!(parsed.message, "fix the lint");
    assert_eq!(parsed.interrupt, Some(true));
}

#[tokio::test]
async fn the_agent_listing_names_each_profile_and_its_agent() {
    let (engine, _data) =
        crate::acp::orchestrator::engine_with_installed(&[], &["codex", "opencode"]).await;
    engine
        .update_settings(|settings| {
            settings.profiles = vec![
                SubagentProfile {
                    model: Some("gpt-5.5-mini".to_string()),
                    mode: Some("full-access".to_string()),
                    config_options: [("reasoning".to_string(), "low".to_string())].into(),
                    approvals: SubagentApprovals::AllowAll,
                    description: Some("Quick UI tweaks.".to_string()),
                    ..SubagentProfile::default_for("acp-registry:codex")
                },
                SubagentProfile {
                    id: "codex-off".to_string(),
                    enabled: false,
                    ..SubagentProfile::default_for("acp-registry:codex")
                },
                SubagentProfile {
                    id: "gone".to_string(),
                    ..SubagentProfile::default_for("acp-registry:uninstalled")
                },
            ];
        })
        .unwrap();
    let reply = list_agents(&engine);
    assert!(reply.ok);
    assert_eq!(
        reply.result.unwrap()["agents"],
        json!([
            {
                "agentId": "acp-registry:codex",
                "name": "codex",
                "agent": "acp-registry:codex",
                "allowed": true,
                "defaultModel": "gpt-5.5-mini",
                "description": "Quick UI tweaks.",
            },
            {
                "agentId": "codex-off",
                "name": "codex",
                "agent": "acp-registry:codex",
                "allowed": false,
                "defaultModel": null,
                "description": null,
            },
            {
                "agentId": "acp-registry:opencode",
                "name": "opencode",
                "agent": "acp-registry:opencode",
                "allowed": true,
                "defaultModel": null,
                "description": null,
            },
        ]),
        "the mode, config options and approvals stay with the user"
    );
}

#[test]
fn a_start_cannot_set_the_childs_mode_config_or_approvals() {
    let schema = serde_json::to_value(rmcp::schemars::schema_for!(SubagentStartInput)).unwrap();
    let mut inputs: Vec<&str> = schema["properties"]
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    inputs.sort_unstable();
    assert_eq!(inputs, ["agent", "model", "task", "title", "workspace"]);
}

#[test]
fn a_settled_worktree_run_serializes_to_the_contract_shape() {
    let summary = RunSummary {
        run: RunId("sub-9f2c1a".to_string()),
        state: RunState::Completed,
        title: "Codex".to_string(),
        ended_at: Some(1_700_000_000_000),
        result: Some("done".to_string()),
        error: None,
        workspace: Some(SubagentWorkspace {
            mode: SubagentWorkspaceMode::Worktree,
            path: Some("/repo/.termul/worktrees/sub-9f2c1a".to_string()),
            branch: Some("troupe/sub/sub-9f2c1a".to_string()),
            base: Some("main @ 42be01e".to_string()),
            diff_stat: Some("2 files changed, +3 -1".to_string()),
        }),
        usage: Some(SubagentUsage {
            tool_uses: Some(5),
            duration_ms: Some(1200),
            ..SubagentUsage::default()
        }),
    };
    assert_eq!(
        summary_json(&summary),
        json!({
            "subagentId": "sub-9f2c1a",
            "state": "completed",
            "title": "Codex",
            "endedAt": 1_700_000_000_000u64,
            "result": "done",
            "workspace": {
                "mode": "worktree",
                "path": "/repo/.termul/worktrees/sub-9f2c1a",
                "branch": "troupe/sub/sub-9f2c1a",
                "base": "main @ 42be01e",
                "diffStat": "2 files changed, +3 -1",
            },
            "usage": { "toolUses": 5, "durationMs": 1200 },
        })
    );
}

#[test]
fn a_running_run_carries_no_settle_fields() {
    let summary = RunSummary {
        run: RunId("sub-000001".to_string()),
        state: RunState::RequiresAction,
        title: "Gemini".to_string(),
        ended_at: None,
        result: None,
        error: None,
        workspace: None,
        usage: None,
    };
    assert_eq!(
        summary_json(&summary),
        json!({ "subagentId": "sub-000001", "state": "requires_action", "title": "Gemini" })
    );
}

#[test]
fn status_with_no_arguments_parses_as_every_run() {
    let input: SubagentStatusInput = parse(None).expect("no arguments parse");
    assert!(input.subagent_ids.is_none());
}

#[test]
fn inputs_use_camel_case() {
    let wait: SubagentWaitInput =
        parse(Some(json!({ "subagentId": "sub-1", "timeoutMs": 5000 }))).expect("wait parses");
    assert_eq!(wait.subagent_id, "sub-1");
    assert_eq!(wait.timeout_ms, Some(5000));
    let start: SubagentStartInput = parse(Some(json!({
        "agent": "codex",
        "task": "fix it",
        "workspace": "shared",
    })))
    .expect("start parses");
    assert_eq!(start.workspace, Some(SubagentWorkspaceInput::Shared));
}

#[test]
fn a_malformed_input_names_the_missing_field() {
    let message = parse::<SubagentRefInput>(Some(json!({ "id": "sub-1" }))).unwrap_err();
    assert!(message.contains("subagentId"), "{message}");
}

#[test]
fn status_previews_a_long_result_and_flags_the_cut() {
    let summary = RunSummary {
        run: RunId("sub-000002".to_string()),
        state: RunState::Completed,
        title: "Codex".to_string(),
        ended_at: Some(5),
        result: Some("é".repeat(1_500)),
        error: None,
        workspace: None,
        usage: None,
    };
    let value = status_json(&summary);
    assert_eq!(value["result"], json!("é".repeat(1_000)));
    assert_eq!(value["resultTruncated"], json!(true));
    assert_eq!(
        summary_json(&summary)["result"],
        json!("é".repeat(1_500)),
        "wait keeps the whole result"
    );
    let short = RunSummary {
        result: Some("done".to_string()),
        ..summary
    };
    assert_eq!(status_json(&short), summary_json(&short));
}

#[test]
fn start_and_wait_descriptions_document_background_wake_and_keep_wait_cap() {
    use crate::acp::host_mcp::subagent_tools::{
        BACKGROUND_WAKE_HINT, START_DESCRIPTION, WAIT_DESCRIPTION, WAIT_MAX_MS,
    };
    assert!(START_DESCRIPTION.contains(BACKGROUND_WAKE_HINT));
    assert!(WAIT_DESCRIPTION.contains("Waiting is optional"));
    assert_eq!(WAIT_MAX_MS, 45_000);
    assert!(WAIT_DESCRIPTION.contains("maximum 45000"));
    assert!(WAIT_DESCRIPTION.contains("tell the user, then end your turn"));
}

#[test]
fn task_create_input_uses_camel_case_and_preserves_dependency_order() {
    let input: SubagentTaskCreateInput = parse(Some(json!({
        "tasks": [
            {
                "key": "scan",
                "title": "Scan",
                "task": "scan the repo",
                "agent": "codex",
                "workspace": "shared",
                "model": "gpt-5.5",
            },
            {
                "key": "patch",
                "title": "Patch",
                "task": "patch it",
                "agent": "codex",
                "dependsOn": ["scan", "task-existing"],
            }
        ]
    })))
    .expect("task create parses");
    assert_eq!(input.tasks.len(), 2);
    assert_eq!(
        input.tasks[0].workspace,
        Some(SubagentWorkspaceInput::Shared)
    );
    assert_eq!(input.tasks[0].model.as_deref(), Some("gpt-5.5"));
    assert_eq!(
        input.tasks[1].depends_on,
        vec!["scan".to_string(), "task-existing".to_string()]
    );

    let cancel: SubagentTaskCancelInput =
        parse(Some(json!({ "taskId": "task-abc" }))).expect("cancel parses");
    assert_eq!(cancel.task_id, "task-abc");
}

#[test]
fn task_create_and_list_entries_serialize_to_the_contract_shapes() {
    let task = TaskSnapshot {
        task_id: TaskId("task-abc123".to_string()),
        key: "scan".to_string(),
        title: "Scan".to_string(),
        state: crate::acp::orchestrator::TaskState::Running,
        depends_on: vec![TaskId("task-dep".to_string())],
        subagent_id: Some(RunId("sub-abc123".to_string())),
        ended_at: None,
    };
    assert_eq!(
        task_create_json(&task),
        json!({
            "taskId": "task-abc123",
            "key": "scan",
            "state": "running",
            "subagentId": "sub-abc123",
        })
    );
    assert_eq!(
        task_list_json(&task),
        json!({
            "taskId": "task-abc123",
            "title": "Scan",
            "state": "running",
            "dependsOn": ["task-dep"],
            "subagentId": "sub-abc123",
        })
    );

    let ended = TaskSnapshot {
        state: crate::acp::orchestrator::TaskState::Blocked,
        subagent_id: None,
        ended_at: Some(42),
        ..task
    };
    assert_eq!(
        task_list_json(&ended),
        json!({
            "taskId": "task-abc123",
            "title": "Scan",
            "state": "blocked",
            "dependsOn": ["task-dep"],
            "endedAt": 42,
        })
    );
}

#[test]
fn task_tool_descriptions_tell_the_agent_the_host_starts_tasks_and_not_to_poll() {
    use crate::acp::host_mcp::subagent_tools::{
        TASK_CANCEL_DESCRIPTION, TASK_CREATE_DESCRIPTION, TASK_LIST_DESCRIPTION,
    };
    assert!(TASK_CREATE_DESCRIPTION.contains("The host starts each task"));
    assert!(TASK_CREATE_DESCRIPTION.contains("Do not poll"));
    assert!(TASK_CREATE_DESCRIPTION.contains("end your turn"));
    assert!(TASK_LIST_DESCRIPTION.contains("do not poll"));
    assert!(TASK_CANCEL_DESCRIPTION.contains("dependents become blocked"));
}

#[tokio::test]
async fn task_create_maps_an_unknown_agent_to_the_start_refusal_contract() {
    let (engine, _data) = crate::acp::orchestrator::engine_with_installed(&[], &["codex"]).await;
    let caller = CallerRef {
        agent: AgentId("agent-x".to_string()),
        session: SessionId("chat-x".to_string()),
    };
    let error = engine
        .create_tasks(
            caller,
            vec![TaskSpec {
                key: "scan".to_string(),
                title: "Scan".to_string(),
                task: "scan".to_string(),
                agent: "missing".to_string(),
                workspace: SubagentWorkspaceMode::Shared,
                model: None,
                depends_on: Vec::new(),
            }],
        )
        .await
        .expect_err("unknown agent refuses the batch");
    let TaskCreateError::Start(error) = error else {
        panic!("the start gate refuses before the graph is mutated: {error:?}");
    };
    let reply = start_refusal(&error);
    assert!(!reply.ok);
    assert_eq!(reply.code.as_deref(), Some("unknown_agent"));
    assert_eq!(reply.result.as_ref().unwrap()["code"], "unknown_agent");
}

#[tokio::test]
async fn message_parent_wire_refusals_and_input_bounds() {
    let (engine, _data) = crate::acp::orchestrator::engine_with_installed(&[], &[]).await;
    let caller = CallerRef {
        agent: AgentId("agent-x".to_string()),
        session: SessionId("chat-x".to_string()),
    };

    // A plain chat session is not an orchestrated sub-agent.
    let reply = message_parent(
        &engine,
        caller.clone(),
        MessageParentInput {
            message: "progress".to_string(),
        },
    );
    assert!(!reply.ok);
    assert_eq!(reply.code.as_deref(), Some("not_a_subagent"));
    assert_eq!(reply.result.as_ref().unwrap()["code"], "not_a_subagent");

    // The 1..8000 char bound is enforced before the engine sees the call.
    let empty = message_parent(
        &engine,
        caller.clone(),
        MessageParentInput {
            message: String::new(),
        },
    );
    assert_eq!(empty.code.as_deref(), Some("invalid_input"));
    let long = message_parent(
        &engine,
        caller,
        MessageParentInput {
            message: "x".repeat(8_001),
        },
    );
    assert_eq!(long.code.as_deref(), Some("invalid_input"));
    let max = message_parent(
        &engine,
        CallerRef {
            agent: AgentId("agent-x".to_string()),
            session: SessionId("chat-x".to_string()),
        },
        MessageParentInput {
            message: "x".repeat(8_000),
        },
    );
    assert_eq!(
        max.code.as_deref(),
        Some("not_a_subagent"),
        "8000 chars passes validation and reaches the engine"
    );
}

#[test]
fn answer_input_uses_camel_case_and_message_input_parses() {
    let answer: SubagentAnswerInput = parse(Some(json!({
        "subagentId": "sub-1",
        "questionId": "q-1",
        "answers": ["Yes", "because"],
    })))
    .expect("answer parses");
    assert_eq!(answer.subagent_id, "sub-1");
    assert_eq!(answer.question_id, "q-1");
    assert_eq!(
        answer.answers,
        vec!["Yes".to_string(), "because".to_string()]
    );

    let message: MessageParentInput =
        parse(Some(json!({ "message": "hi" }))).expect("message parses");
    assert_eq!(message.message, "hi");
}
