use super::*;
use crate::acp::config::{AgentConfig, SessionId};
use crate::acp::session_persistence::{SessionPersistence, SessionRegistration};
use agent_client_protocol::v1::schema::{ListSessionsResponse, ResumeSessionResponse, SessionInfo};
use serde_json::json;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

const WORKTREE_MOCK_AGENT: &str = r#"
import json, os, sys

def send(obj):
    sys.stdout.write(json.dumps(obj) + "\n")
    sys.stdout.flush()

expected_cwd = os.environ["MOCK_EXPECTED_CWD"]
target_sid = os.environ.get("MOCK_SESSION_ID", "ses_wt_1")
include_data_dir = os.environ.get("MOCK_INCLUDE_DATA_DIR", "1") == "1"
supports_list = os.environ.get("MOCK_SUPPORTS_LIST", "1") == "1"
always_fail = os.environ.get("MOCK_ALWAYS_FAIL", "0") == "1"

for line in sys.stdin:
    line = line.strip()
    if not line:
        continue
    msg = json.loads(line)
    method, rid = msg.get("method"), msg.get("id")
    if method == "initialize":
        session_caps = {"resume": {}, "close": {}, "additionalDirectories": {}}
        if supports_list:
            session_caps["list"] = {}
        send({"jsonrpc": "2.0", "id": rid, "result": {
            "protocolVersion": 1,
            "agentCapabilities": {
                "loadSession": True,
                "sessionCapabilities": session_caps,
            },
            "authMethods": [],
        }})
    elif method in ("session/resume", "session/load"):
        params = msg.get("params", {})
        cwd = params.get("cwd", "")
        if not always_fail and os.path.normpath(cwd) == os.path.normpath(expected_cwd):
            send({"jsonrpc": "2.0", "id": rid, "result": {}})
        else:
            err = {
                "code": -32602,
                "message": f"Invalid params: session {target_sid} does not belong to cwd: {cwd}",
            }
            if include_data_dir:
                err["data"] = {"directory": expected_cwd}
            send({"jsonrpc": "2.0", "id": rid, "error": err})
    elif method == "session/list":
        params = msg.get("params", {})
        cursor = params.get("cursor")
        if cursor is None:
            send({"jsonrpc": "2.0", "id": rid, "result": {
                "sessions": [{"sessionId": "other-session", "cwd": "/tmp/other"}],
                "nextCursor": "page-2",
            }})
        else:
            send({"jsonrpc": "2.0", "id": rid, "result": {
                "sessions": [{"sessionId": target_sid, "cwd": expected_cwd}],
            }})
    elif method == "session/close":
        send({"jsonrpc": "2.0", "id": rid, "result": {}})
"#;

pub(super) fn run_git_checked(cwd: &Path, args: &[&str]) {
    let output = Command::new("git")
        .args(args)
        .current_dir(cwd)
        .output()
        .expect("git must be installed");
    assert!(
        output.status.success(),
        "git {:?} failed: stdout={} stderr={}",
        args,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

pub(super) fn init_git_repo(repo_dir: &Path) {
    std::fs::create_dir_all(repo_dir).unwrap();
    run_git_checked(repo_dir, &["init"]);
    run_git_checked(repo_dir, &["config", "user.email", "test@example.com"]);
    run_git_checked(repo_dir, &["config", "user.name", "Test User"]);
    std::fs::write(repo_dir.join("README.md"), "hello\n").unwrap();
    run_git_checked(repo_dir, &["add", "README.md"]);
    run_git_checked(repo_dir, &["commit", "-m", "init"]);
}

fn init_repo_with_worktree(base: &Path) -> (PathBuf, PathBuf) {
    let main_repo = base.join("main-repo");
    let worktree_dir = base.join("external-worktree");
    init_git_repo(&main_repo);
    run_git_checked(
        &main_repo,
        &[
            "worktree",
            "add",
            "-b",
            "feat/worktree",
            worktree_dir.to_str().unwrap(),
        ],
    );
    (main_repo, worktree_dir)
}

fn cwd_mismatch_error(
    session_id: &str,
    failed_cwd: &str,
    hinted_dir: Option<&str>,
) -> agent_client_protocol::Error {
    let mut err = agent_client_protocol::Error::new(
        i32::from(agent_client_protocol::ErrorCode::INVALID_PARAMS),
        format!("Invalid params: session {session_id} does not belong to cwd: {failed_cwd}"),
    );
    if let Some(dir) = hinted_dir {
        err = err.data(json!({ "directory": dir }));
    }
    err
}

#[test]
fn detect_cwd_mismatch_matches_opencode_shapes_and_ignores_unrelated_errors() {
    let phrase_only = cwd_mismatch_error("ses_1", "/repo", None);
    assert_eq!(
        detect_cwd_mismatch(&phrase_only),
        Some(CwdMismatch {
            hinted_directory: None
        })
    );

    let with_hint = cwd_mismatch_error("ses_1", "/repo", Some("/wt"));
    assert_eq!(
        detect_cwd_mismatch(&with_hint),
        Some(CwdMismatch {
            hinted_directory: Some("/wt".to_string())
        })
    );

    let bare_invalid_params = agent_client_protocol::Error::invalid_params()
        .data(json!({ "directory": "/wt/from-data" }));
    assert_eq!(
        detect_cwd_mismatch(&bare_invalid_params),
        Some(CwdMismatch {
            hinted_directory: Some("/wt/from-data".to_string())
        })
    );

    let wrong_code = agent_client_protocol::Error::new(
        i32::from(agent_client_protocol::ErrorCode::INTERNAL_ERROR),
        "session ses_1 does not belong to cwd: /repo",
    );
    assert_eq!(detect_cwd_mismatch(&wrong_code), None);

    let unrelated_param = agent_client_protocol::Error::new(
        i32::from(agent_client_protocol::ErrorCode::INVALID_PARAMS),
        "Invalid params: unsupported mcpServer transport",
    )
    .data(json!({ "directory": "/wt" }));
    assert_eq!(detect_cwd_mismatch(&unrelated_param), None);
}

/// The refusals of the agents that are offered here, each as its code sends it.
#[test]
fn a_session_the_agent_does_not_have_is_told_whatever_code_it_sends() {
    let id = "Ses_4f";
    let refusal = |code: i32, message: &str, data: Option<Value>| {
        let error = agent_client_protocol::Error::new(code, message);
        let error = match data {
            Some(data) => error.data(data),
            None => error,
        };
        reopen_err_wire_string(error, id)
    };
    let lost = [
        (-32002, "Resource not found", None),
        (
            -32602,
            "Invalid params: session not found: Ses_4f",
            Some(json!({ "sessionId": id })),
        ),
        (
            -32602,
            "Invalid params",
            Some(json!({ "message": "Session \"Ses_4f\" not found" })),
        ),
        (
            -32603,
            "Internal error",
            Some(json!(
                "cannot load session Ses_4f: session 'Ses_4f' not found; run it again"
            )),
        ),
        (
            -32603,
            "Internal error",
            Some(json!({ "details": "Invalid session identifier \"Ses_4f\". Use a listed one." })),
        ),
        (
            -32603,
            "Internal error",
            Some(json!({ "details": "No previous sessions found for this project." })),
        ),
        (
            -32603,
            "Internal error",
            Some(json!({ "details": "ACP session not found: Ses_4f" })),
        ),
        (-32603, "Session not found", None),
    ];
    for (code, message, data) in lost {
        let wire = refusal(code, message, data.clone());
        assert!(
            wire.starts_with(ACP_RESOURCE_NOT_FOUND_PREFIX),
            "{code} {message} {data:?}: {wire}"
        );
    }

    let other = [
        (-32000, "Session not found: Ses_4f", None),
        (-32603, "Internal error", None),
        (-32603, "Session not found: Ses_other", None),
        (-32603, "Login session not found, sign in again", None),
        (
            -32603,
            "Internal error",
            Some(json!("cannot load session Ses_4f: disk quota exceeded")),
        ),
        (
            -32603,
            "Failed to load session \"Ses_4f\": file not found",
            None,
        ),
        (-32602, "Model not found", None),
        (
            -32602,
            "Invalid params: session Ses_4f does not belong to cwd: /repo",
            None,
        ),
    ];
    for (code, message, data) in other {
        let wire = refusal(code, message, data.clone());
        assert!(
            !wire.starts_with(ACP_RESOURCE_NOT_FOUND_PREFIX),
            "{code} {message} {data:?}: {wire}"
        );
    }
}

#[tokio::test]
async fn recovers_from_error_data_directory_and_recomputes_additional_directories() {
    let base = std::env::temp_dir().join(format!("troupe-reopen-data-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&base).unwrap();
    let (main_repo, worktree_dir) = init_repo_with_worktree(&base);
    let extra_other = base.join("extra-other");
    std::fs::create_dir_all(&extra_other).unwrap();

    type ReopenAttempt = (String, Vec<PathBuf>);
    let state = Mutex::new(DriverState::new());
    let seen_attempts: Arc<Mutex<Vec<ReopenAttempt>>> = Arc::new(Mutex::new(Vec::new()));
    let list_calls = Arc::new(AtomicUsize::new(0));

    let wt_str = worktree_dir.to_string_lossy().to_string();
    let main_str = main_repo.to_string_lossy().to_string();
    let attempts_ref = Arc::clone(&seen_attempts);
    let wt_for_cb = wt_str.clone();
    let list_calls_ref = Arc::clone(&list_calls);

    let outcome = run_session_reopen_with(
        ReopenRequest {
            op: "session/resume",
            session_id: "ses_data_1",
            cwd: &main_str,
            additional_directories: &[worktree_dir.clone(), extra_other.clone()],
            supports_session_list: true,
        },
        &state,
        move |cwd, dirs| {
            let attempts_ref = Arc::clone(&attempts_ref);
            let wt_for_cb = wt_for_cb.clone();
            async move {
                attempts_ref.lock().push((cwd.clone(), dirs));
                if cwd == wt_for_cb {
                    Ok(ResumeSessionResponse::new())
                } else {
                    Err(cwd_mismatch_error("ses_data_1", &cwd, Some(&wt_for_cb)))
                }
            }
        },
        move |_cursor| {
            let list_calls_ref = Arc::clone(&list_calls_ref);
            async move {
                list_calls_ref.fetch_add(1, Ordering::SeqCst);
                Ok(ListSessionsResponse::new(vec![]))
            }
        },
    )
    .await
    .expect("reopen should recover from error.data.directory");

    assert_eq!(outcome.recovered_cwd.as_deref(), Some(wt_str.as_str()));
    assert_eq!(list_calls.load(Ordering::SeqCst), 0);
    assert_eq!(state.lock().session_root("ses_data_1"), Some(worktree_dir));

    let attempts = seen_attempts.lock().clone();
    assert_eq!(attempts.len(), 2);
    assert_eq!(attempts[0].0, main_str);
    assert_eq!(attempts[1].0, wt_str);
    // Recovered worktree cwd is stripped from additional_directories; unrelated extras stay.
    assert_eq!(attempts[1].1, vec![extra_other]);

    let _ = std::fs::remove_dir_all(&base);
}

#[tokio::test]
async fn recovers_via_paginated_session_list_fallback() {
    let base = std::env::temp_dir().join(format!("troupe-reopen-list-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&base).unwrap();
    let (main_repo, worktree_dir) = init_repo_with_worktree(&base);

    let state = Mutex::new(DriverState::new());
    let main_str = main_repo.to_string_lossy().to_string();
    let wt_str = worktree_dir.to_string_lossy().to_string();
    let wt_for_reopen = wt_str.clone();
    let wt_for_list = worktree_dir.clone();
    let list_calls = Arc::new(AtomicUsize::new(0));
    let list_calls_ref = Arc::clone(&list_calls);

    let outcome = run_session_reopen_with(
        ReopenRequest {
            op: "session/load",
            session_id: "ses_list_1",
            cwd: &main_str,
            additional_directories: &[],
            supports_session_list: true,
        },
        &state,
        move |cwd, _dirs| {
            let wt_for_reopen = wt_for_reopen.clone();
            async move {
                if cwd == wt_for_reopen {
                    Ok(LoadSessionResponse::new())
                } else {
                    Err(cwd_mismatch_error("ses_list_1", &cwd, None))
                }
            }
        },
        move |cursor| {
            let list_calls_ref = Arc::clone(&list_calls_ref);
            let wt_for_list = wt_for_list.clone();
            async move {
                list_calls_ref.fetch_add(1, Ordering::SeqCst);
                if cursor.is_none() {
                    Ok(
                        ListSessionsResponse::new(vec![SessionInfo::new("other", "/tmp/other")])
                            .next_cursor("cursor-page-2".to_string()),
                    )
                } else {
                    Ok(ListSessionsResponse::new(vec![SessionInfo::new(
                        "ses_list_1",
                        wt_for_list,
                    )]))
                }
            }
        },
    )
    .await
    .expect("reopen should recover via paginated session/list");

    assert_eq!(list_calls.load(Ordering::SeqCst), 2);
    assert_eq!(outcome.recovered_cwd.as_deref(), Some(wt_str.as_str()));
    assert_eq!(state.lock().session_root("ses_list_1"), Some(worktree_dir));

    let _ = std::fs::remove_dir_all(&base);
}

#[tokio::test]
async fn caps_session_list_pagination_at_max_pages() {
    let base = std::env::temp_dir().join(format!("troupe-reopen-cap-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&base).unwrap();
    let main_repo = base.join("main-repo");
    init_git_repo(&main_repo);
    let main_str = main_repo.to_string_lossy().to_string();

    let state = Mutex::new(DriverState::new());
    let reopen_calls = Arc::new(AtomicUsize::new(0));
    let reopen_calls_ref = Arc::clone(&reopen_calls);
    let list_calls = Arc::new(AtomicUsize::new(0));
    let list_calls_ref = Arc::clone(&list_calls);

    let err = run_session_reopen_with(
        ReopenRequest {
            op: "session/resume",
            session_id: "ses_missing",
            cwd: &main_str,
            additional_directories: &[],
            supports_session_list: true,
        },
        &state,
        move |cwd, _dirs| {
            let reopen_calls_ref = Arc::clone(&reopen_calls_ref);
            async move {
                reopen_calls_ref.fetch_add(1, Ordering::SeqCst);
                Err::<ResumeSessionResponse, _>(cwd_mismatch_error("ses_missing", &cwd, None))
            }
        },
        move |_cursor| {
            let list_calls_ref = Arc::clone(&list_calls_ref);
            async move {
                let page = list_calls_ref.fetch_add(1, Ordering::SeqCst) + 1;
                Ok(
                    ListSessionsResponse::new(vec![SessionInfo::new("other", "/tmp/other")])
                        .next_cursor(format!("page-{page}")),
                )
            }
        },
    )
    .await
    .expect_err("should stop after page cap");

    assert!(err.contains("does not belong to cwd"), "err={err}");
    assert_eq!(reopen_calls.load(Ordering::SeqCst), 1);
    assert_eq!(list_calls.load(Ordering::SeqCst), MAX_LIST_SESSIONS_PAGES);

    let _ = std::fs::remove_dir_all(&base);
}

#[tokio::test]
async fn rejects_unrelated_git_repository_without_retrying() {
    let base = std::env::temp_dir().join(format!("troupe-reopen-unrel-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&base).unwrap();
    let main_repo = base.join("main-repo");
    let other_repo = base.join("other-repo");
    init_git_repo(&main_repo);
    init_git_repo(&other_repo);

    let main_str = main_repo.to_string_lossy().to_string();
    let other_str = other_repo.to_string_lossy().to_string();
    let state = Mutex::new(DriverState::new());
    let attempts = Arc::new(AtomicUsize::new(0));
    let attempts_ref = Arc::clone(&attempts);
    let other_for_cb = other_str.clone();

    let err = run_session_reopen_with(
        ReopenRequest {
            op: "session/resume",
            session_id: "ses_unrel",
            cwd: &main_str,
            additional_directories: &[],
            supports_session_list: false,
        },
        &state,
        move |cwd, _dirs| {
            let attempts_ref = Arc::clone(&attempts_ref);
            let other_for_cb = other_for_cb.clone();
            async move {
                attempts_ref.fetch_add(1, Ordering::SeqCst);
                Err::<ResumeSessionResponse, _>(cwd_mismatch_error(
                    "ses_unrel",
                    &cwd,
                    Some(&other_for_cb),
                ))
            }
        },
        |_cursor| async { Ok(ListSessionsResponse::new(vec![])) },
    )
    .await
    .expect_err("unrelated repo must be rejected");

    assert!(err.contains("does not belong to cwd"), "err={err}");
    assert_eq!(attempts.load(Ordering::SeqCst), 1);
    assert_eq!(state.lock().session_root("ses_unrel"), None);

    let _ = std::fs::remove_dir_all(&base);
}

#[tokio::test]
async fn returns_clear_error_when_discovered_worktree_no_longer_exists() {
    let base = std::env::temp_dir().join(format!("troupe-reopen-gone-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&base).unwrap();
    let main_repo = base.join("main-repo");
    init_git_repo(&main_repo);
    let deleted_worktree = base.join("deleted-worktree");

    let main_str = main_repo.to_string_lossy().to_string();
    let deleted_str = deleted_worktree.to_string_lossy().to_string();
    let state = Mutex::new(DriverState::new());
    let attempts = Arc::new(AtomicUsize::new(0));
    let attempts_ref = Arc::clone(&attempts);
    let deleted_for_cb = deleted_str.clone();

    let err = run_session_reopen_with(
        ReopenRequest {
            op: "session/resume",
            session_id: "ses_gone",
            cwd: &main_str,
            additional_directories: &[],
            supports_session_list: false,
        },
        &state,
        move |cwd, _dirs| {
            let attempts_ref = Arc::clone(&attempts_ref);
            let deleted_for_cb = deleted_for_cb.clone();
            async move {
                attempts_ref.fetch_add(1, Ordering::SeqCst);
                Err::<ResumeSessionResponse, _>(cwd_mismatch_error(
                    "ses_gone",
                    &cwd,
                    Some(&deleted_for_cb),
                ))
            }
        },
        |_cursor| async { Ok(ListSessionsResponse::new(vec![])) },
    )
    .await
    .expect_err("deleted worktree must fail without retry");

    assert_eq!(attempts.load(Ordering::SeqCst), 1);
    assert!(
        err.contains("worktree directory no longer exists on disk"),
        "expected actionable deleted-worktree message, got: {err}"
    );
    assert!(err.contains("deleted-worktree"), "err={err}");

    let _ = std::fs::remove_dir_all(&base);
}

#[tokio::test]
async fn rejects_quick_chat_reserved_folder_without_retrying() {
    let base = std::env::temp_dir().join(format!("troupe-reopen-qc-{}", uuid::Uuid::new_v4()));
    let quick_root = base.join("quick-chats");
    let main_repo = base.join("main-repo");
    std::fs::create_dir_all(&quick_root).unwrap();
    init_git_repo(&main_repo);
    let quick_folder = quick_root.join("chat-abc");
    // Even if a worktree were placed under quick-chats, the quick-chat boundary rejects it.
    run_git_checked(
        &main_repo,
        &[
            "worktree",
            "add",
            "-b",
            "feat/qc-escape",
            quick_folder.to_str().unwrap(),
        ],
    );

    let _quick_guard = crate::acp::quick_chat::set_quick_chat_root_for_test(&quick_root);

    let main_str = main_repo.to_string_lossy().to_string();
    let quick_str = quick_folder.to_string_lossy().to_string();
    let state = Mutex::new(DriverState::new());
    let attempts = Arc::new(AtomicUsize::new(0));
    let attempts_ref = Arc::clone(&attempts);
    let quick_for_cb = quick_str.clone();

    let err = run_session_reopen_with(
        ReopenRequest {
            op: "session/resume",
            session_id: "ses_qc",
            cwd: &main_str,
            additional_directories: &[],
            supports_session_list: false,
        },
        &state,
        move |cwd, _dirs| {
            let attempts_ref = Arc::clone(&attempts_ref);
            let quick_for_cb = quick_for_cb.clone();
            async move {
                attempts_ref.fetch_add(1, Ordering::SeqCst);
                Err::<ResumeSessionResponse, _>(cwd_mismatch_error(
                    "ses_qc",
                    &cwd,
                    Some(&quick_for_cb),
                ))
            }
        },
        |_cursor| async { Ok(ListSessionsResponse::new(vec![])) },
    )
    .await
    .expect_err("quick-chat folder must be rejected");

    assert!(err.contains("does not belong to cwd"), "err={err}");
    assert_eq!(attempts.load(Ordering::SeqCst), 1);

    let _ = std::fs::remove_dir_all(&base);
}

#[tokio::test]
async fn enforces_single_retry_bound_when_retry_still_fails() {
    let base = std::env::temp_dir().join(format!("troupe-reopen-once-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&base).unwrap();
    let (main_repo, worktree_dir) = init_repo_with_worktree(&base);

    let main_str = main_repo.to_string_lossy().to_string();
    let wt_str = worktree_dir.to_string_lossy().to_string();
    let state = Mutex::new(DriverState::new());
    let attempts = Arc::new(AtomicUsize::new(0));
    let attempts_ref = Arc::clone(&attempts);
    let wt_for_cb = wt_str.clone();

    let err = run_session_reopen_with(
        ReopenRequest {
            op: "session/resume",
            session_id: "ses_loop",
            cwd: &main_str,
            additional_directories: &[],
            supports_session_list: false,
        },
        &state,
        move |cwd, _dirs| {
            let attempts_ref = Arc::clone(&attempts_ref);
            let wt_for_cb = wt_for_cb.clone();
            async move {
                attempts_ref.fetch_add(1, Ordering::SeqCst);
                Err::<ResumeSessionResponse, _>(cwd_mismatch_error(
                    "ses_loop",
                    &cwd,
                    Some(&wt_for_cb),
                ))
            }
        },
        |_cursor| async { Ok(ListSessionsResponse::new(vec![])) },
    )
    .await
    .expect_err("failing retry must surface error after single retry");

    assert!(err.contains("does not belong to cwd"), "err={err}");
    assert_eq!(attempts.load(Ordering::SeqCst), 2);
    assert_eq!(state.lock().session_root("ses_loop"), None);

    let _ = std::fs::remove_dir_all(&base);
}

#[tokio::test]
async fn rejects_same_directory_and_non_git_directory_without_retrying() {
    let base = std::env::temp_dir().join(format!("troupe-reopen-edge-{}", uuid::Uuid::new_v4()));
    let main_repo = base.join("main-repo");
    let plain_dir = base.join("plain-dir");
    init_git_repo(&main_repo);
    std::fs::create_dir_all(&plain_dir).unwrap();

    let main_str = main_repo.to_string_lossy().to_string();
    let main_with_slash = format!("{main_str}/");
    let plain_str = plain_dir.to_string_lossy().to_string();

    for (label, hinted) in [("same_dir", main_with_slash), ("non_git", plain_str)] {
        let state = Mutex::new(DriverState::new());
        let attempts = Arc::new(AtomicUsize::new(0));
        let attempts_ref = Arc::clone(&attempts);
        let hinted_cb = hinted.clone();
        let err = run_session_reopen_with(
            ReopenRequest {
                op: "session/resume",
                session_id: "ses_edge",
                cwd: &main_str,
                additional_directories: &[],
                supports_session_list: false,
            },
            &state,
            move |cwd, _dirs| {
                let attempts_ref = Arc::clone(&attempts_ref);
                let hinted_cb = hinted_cb.clone();
                async move {
                    attempts_ref.fetch_add(1, Ordering::SeqCst);
                    Err::<ResumeSessionResponse, _>(cwd_mismatch_error(
                        "ses_edge",
                        &cwd,
                        Some(&hinted_cb),
                    ))
                }
            },
            |_cursor| async { Ok(ListSessionsResponse::new(vec![])) },
        )
        .await
        .expect_err("edge case must be rejected without retry");

        assert!(
            err.contains("does not belong to cwd"),
            "case={label} err={err}"
        );
        assert_eq!(attempts.load(Ordering::SeqCst), 1, "case={label}");
    }

    let _ = std::fs::remove_dir_all(&base);
}

#[tokio::test]
async fn resume_session_recovers_when_opencode_relocated_session_to_worktree() {
    let Some(python) = super::super::real_loop_tests::find_python() else {
        return;
    };
    let _serial = super::super::real_loop_tests::TIMEOUT_TEST_LOCK
        .lock()
        .await;
    let base = std::env::temp_dir().join(format!("troupe-reopen-1976-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&base).unwrap();
    let (main_repo, worktree_dir) = init_repo_with_worktree(&base);

    let script = base.join("mock_opencode.py");
    std::fs::write(&script, WORKTREE_MOCK_AGENT).unwrap();

    let store_dir = base.join("sessions");
    let persistence = SessionPersistence::open(store_dir.clone())
        .await
        .expect("open persistence");
    persistence
        .register_session(SessionRegistration {
            session_id: "ses_wt_1".to_string(),
            stable_agent_namespace: Some("opencode".to_string()),
            runtime_agent_id: Some("runtime-1".to_string()),
            project_id: Some("proj-1".to_string()),
            cwd: main_repo.clone(),
            ..Default::default()
        })
        .await
        .expect("register session");

    let acp = Arc::new(AcpManager::with_persistence(vec![], persistence.clone()));
    let wt_str = worktree_dir.to_string_lossy().to_string();
    let mut env = HashMap::new();
    env.insert("MOCK_EXPECTED_CWD".to_string(), wt_str.clone());
    env.insert("MOCK_INCLUDE_DATA_DIR".to_string(), "1".to_string());

    let spawned = acp
        .spawn(AgentConfig {
            config_id: None,
            name: "opencode".to_string(),
            command: python.to_string(),
            args: vec!["-u".to_string(), script.to_string_lossy().to_string()],
            env,
            allow_terminal: false,
        })
        .await
        .expect("spawn mock opencode");

    let outcome = acp
        .resume_session(
            &spawned.agent_id,
            SessionId("ses_wt_1".to_string()),
            main_repo.to_string_lossy().to_string(),
            vec![],
            None,
        )
        .await
        .expect("resume_session should recover after worktree relocation");

    assert_eq!(outcome.recovered_cwd.as_deref(), Some(wt_str.as_str()));
    assert_eq!(persistence.metadata("ses_wt_1").unwrap().cwd, wt_str);
    assert_eq!(persistence.list_sessions()[0].cwd, wt_str);

    acp.kill_all().await;
    persistence.shutdown().await.unwrap();

    // Verify updated cwd survives a full persistence reload from disk.
    let reopened = SessionPersistence::open(store_dir).await.unwrap();
    assert_eq!(reopened.metadata("ses_wt_1").unwrap().cwd, wt_str);
    reopened.shutdown().await.unwrap();

    let _ = std::fs::remove_dir_all(&base);
}

#[tokio::test]
async fn load_session_recovers_via_session_list_fallback_and_persists_cwd() {
    let Some(python) = super::super::real_loop_tests::find_python() else {
        return;
    };
    let _serial = super::super::real_loop_tests::TIMEOUT_TEST_LOCK
        .lock()
        .await;
    let base =
        std::env::temp_dir().join(format!("troupe-reopen-1976-load-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&base).unwrap();
    let (main_repo, worktree_dir) = init_repo_with_worktree(&base);

    let script = base.join("mock_opencode.py");
    std::fs::write(&script, WORKTREE_MOCK_AGENT).unwrap();

    let store_dir = base.join("sessions");
    let persistence = SessionPersistence::open(store_dir.clone())
        .await
        .expect("open persistence");
    persistence
        .register_session(SessionRegistration {
            session_id: "ses_wt_load".to_string(),
            stable_agent_namespace: Some("opencode".to_string()),
            runtime_agent_id: Some("runtime-1".to_string()),
            project_id: Some("proj-1".to_string()),
            cwd: main_repo.clone(),
            ..Default::default()
        })
        .await
        .expect("register session");

    let acp = Arc::new(AcpManager::with_persistence(vec![], persistence.clone()));
    let wt_str = worktree_dir.to_string_lossy().to_string();
    let mut env = HashMap::new();
    env.insert("MOCK_EXPECTED_CWD".to_string(), wt_str.clone());
    env.insert("MOCK_SESSION_ID".to_string(), "ses_wt_load".to_string());
    env.insert("MOCK_INCLUDE_DATA_DIR".to_string(), "0".to_string());
    env.insert("MOCK_SUPPORTS_LIST".to_string(), "1".to_string());

    let spawned = acp
        .spawn(AgentConfig {
            config_id: None,
            name: "opencode".to_string(),
            command: python.to_string(),
            args: vec!["-u".to_string(), script.to_string_lossy().to_string()],
            env,
            allow_terminal: false,
        })
        .await
        .expect("spawn mock opencode");

    let outcome = acp
        .load_session(
            &spawned.agent_id,
            SessionId("ses_wt_load".to_string()),
            main_repo.to_string_lossy().to_string(),
            vec![],
            None,
        )
        .await
        .expect("load_session should recover via session/list fallback");

    assert_eq!(outcome.recovered_cwd.as_deref(), Some(wt_str.as_str()));
    assert_eq!(persistence.metadata("ses_wt_load").unwrap().cwd, wt_str);

    acp.kill_all().await;
    persistence.shutdown().await.unwrap();
    let _ = std::fs::remove_dir_all(&base);
}

/// An agent that goes silent ends the reopen after the time limit, wherever it does: on the first
/// request, on the list of sessions, or on the request for the folder that it named.
#[tokio::test(start_paused = true)]
async fn a_silent_agent_does_not_hang_the_reopen() {
    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Silent {
        FirstRequest,
        List,
        Retry,
    }
    let base = std::env::temp_dir().join(format!("troupe-reopen-silent-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&base).unwrap();
    let (main_repo, worktree_dir) = init_repo_with_worktree(&base);
    let main_str = main_repo.to_string_lossy().to_string();
    let wt_str = worktree_dir.to_string_lossy().to_string();

    for silent in [Silent::FirstRequest, Silent::List, Silent::Retry] {
        let state = Mutex::new(DriverState::new());
        let (main, named) = (main_str.clone(), wt_str.clone());
        let reopen = run_session_reopen_with(
            ReopenRequest {
                op: "session/resume",
                session_id: "ses_silent",
                cwd: &main_str,
                additional_directories: &[],
                supports_session_list: true,
            },
            &state,
            move |cwd, _dirs| {
                let named = (silent == Silent::Retry).then(|| named.clone());
                let hangs = silent == Silent::FirstRequest || cwd != main;
                async move {
                    if hangs {
                        std::future::pending::<()>().await;
                    }
                    Err::<ResumeSessionResponse, _>(cwd_mismatch_error(
                        "ses_silent",
                        &cwd,
                        named.as_deref(),
                    ))
                }
            },
            |_cursor| std::future::pending(),
        );
        // The clock is paused, so an hour passes at once.
        let error = tokio::time::timeout(Duration::from_secs(3600), reopen)
            .await
            .unwrap_or_else(|_| panic!("{silent:?}: the reopen hangs"))
            .err()
            .unwrap_or_else(|| panic!("{silent:?}: nothing was opened"));
        // Without the list, the agent's own refusal is what the user can act on.
        assert_eq!(
            error.contains("timed out"),
            silent != Silent::List,
            "{silent:?}: {error}"
        );
        assert_eq!(state.lock().session_root("ses_silent"), None, "{silent:?}");
    }
    let _ = std::fs::remove_dir_all(&base);
}

/// Writes down that a reopen was asked for, and answers it once the test says so.
const WAITING_MOCK_AGENT: &str = r#"
import json, os, sys, time

base = os.environ["MOCK_BASE"]

def send(obj):
    sys.stdout.write(json.dumps(obj) + "\n")
    sys.stdout.flush()

for line in sys.stdin:
    if not line.strip():
        continue
    msg = json.loads(line)
    method, rid = msg.get("method"), msg.get("id")
    if method == "initialize":
        send({"jsonrpc": "2.0", "id": rid, "result": {
            "protocolVersion": 1,
            "agentCapabilities": {
                "loadSession": True,
                "sessionCapabilities": {"resume": {}, "close": {}},
            },
            "authMethods": [],
        }})
    elif method in ("session/resume", "session/load"):
        open(os.path.join(base, "asked"), "w").close()
        while not os.path.exists(os.path.join(base, "answer")):
            time.sleep(0.01)
        send({"jsonrpc": "2.0", "id": rid, "result": {}})
    elif rid is not None:
        send({"jsonrpc": "2.0", "id": rid, "result": {}})
"#;

/// After a restart nothing writes a chat's log until it is opened again. The writer is back before
/// the agent hears of the reopen, or what it sends from then on is lost (#621).
#[tokio::test]
async fn a_chat_reopened_after_a_restart_is_recorded_from_the_start() {
    use crate::acp::session_persistence::{PersistedEventRecord, SESSION_SCHEMA_VERSION};
    let Some(python) = super::super::real_loop_tests::find_python() else {
        return;
    };
    let _serial = super::super::real_loop_tests::TIMEOUT_TEST_LOCK
        .lock()
        .await;
    const CHAT: &str = "ses_restarted";
    let event = |seq, text: &str| PersistedEventRecord {
        schema_version: SESSION_SCHEMA_VERSION,
        session_id: CHAT.to_string(),
        seq,
        type_: "user_prompt".to_string(),
        recorded_at: 1,
        payload: json!({ "sessionId": CHAT, "content": [{ "type": "text", "text": text }] }),
    };
    for load in [true, false] {
        let base =
            std::env::temp_dir().join(format!("troupe-reopen-writer-{}", uuid::Uuid::new_v4()));
        let cwd = base.join("work");
        std::fs::create_dir_all(&cwd).unwrap();
        let script = base.join("agent.py");
        std::fs::write(&script, WAITING_MOCK_AGENT).unwrap();
        let store_dir = base.join("sessions");
        let before = SessionPersistence::open(store_dir.clone()).await.unwrap();
        before
            .register_session(SessionRegistration {
                session_id: CHAT.to_string(),
                cwd: cwd.clone(),
                ..Default::default()
            })
            .await
            .unwrap();
        before.enqueue_event(event(1, "before")).unwrap();
        before.shutdown().await.unwrap();

        let persistence = SessionPersistence::open(store_dir).await.unwrap();
        // The shutdown closed the open turn with a record of its own.
        let next = persistence.last_seq(CHAT).unwrap() + 1;
        let after = || event(next, "after");
        assert!(
            persistence.enqueue_event(after()).is_err(),
            "no writer yet"
        );
        let acp = Arc::new(AcpManager::with_persistence(vec![], persistence.clone()));
        let spawned = acp
            .spawn(AgentConfig {
                config_id: None,
                name: "mock".to_string(),
                command: python.to_string(),
                args: vec!["-u".to_string(), script.to_string_lossy().to_string()],
                env: HashMap::from([(
                    "MOCK_BASE".to_string(),
                    base.to_string_lossy().to_string(),
                )]),
                allow_terminal: false,
            })
            .await
            .expect("spawn the mock agent");
        let reopen = async {
            let chat = SessionId(CHAT.to_string());
            let cwd = cwd.to_string_lossy().to_string();
            if load {
                acp.load_session(&spawned.agent_id, chat, cwd, vec![], None).await
            } else {
                acp.resume_session(&spawned.agent_id, chat, cwd, vec![], None).await
            }
        };
        let recorded = async {
            while !base.join("asked").exists() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            let recorded = persistence.enqueue_event(after());
            std::fs::write(base.join("answer"), "").unwrap();
            recorded
        };
        let (reopened, recorded) = tokio::time::timeout(Duration::from_secs(60), async {
            tokio::join!(reopen, recorded)
        })
        .await
        .expect("the reopen goes through");
        reopened.unwrap_or_else(|e| panic!("load {load}: {e}"));
        recorded.unwrap_or_else(|e| panic!("load {load}: the agent works, but nothing records it: {e}"));
        acp.kill_all().await;
        persistence.shutdown().await.unwrap();
        let saved = persistence.replay_after(CHAT, next - 1).unwrap();
        assert_eq!(saved[0].payload["content"][0]["text"], "after", "load {load}");
        let _ = std::fs::remove_dir_all(&base);
    }
}
