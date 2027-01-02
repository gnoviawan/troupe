use std::collections::HashMap;
use std::time::{Duration, SystemTime};

use super::{roomiest_account, ReopenFailure};
use crate::acp::claude_limit::decide::Candidate;

fn candidate(id: &str, ready: bool, percent: f64) -> Candidate {
    Candidate {
        account_id: id.to_string(),
        ready,
        percent: Some(percent),
    }
}

#[test]
fn the_roomiest_account_skips_one_whose_limit_has_not_reset() {
    let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000);
    let candidates = [
        candidate("signed-out", false, 0.0),
        candidate("just-limited", true, 5.0),
        candidate("spare", true, 40.0),
        candidate("full", true, 100.0),
    ];
    let limited = HashMap::from([("just-limited".to_string(), now + Duration::from_secs(60))]);
    assert_eq!(
        roomiest_account(&candidates, &limited, now),
        Some("spare".to_string())
    );
    assert_eq!(
        roomiest_account(&candidates, &limited, now + Duration::from_secs(60)),
        Some("just-limited".to_string())
    );
    assert_eq!(
        roomiest_account(&candidates[3..], &HashMap::new(), now),
        None
    );
}

#[test]
fn a_session_is_gone_only_when_no_later_try_can_open_it() {
    let missing = "ACP_RESOURCE_NOT_FOUND: Resource not found";
    let no_load = "agent does not support session/load (loadSession capability)";
    let no_resume = "agent does not support session/resume";
    let failed = |resume: &str, load: &str| ReopenFailure {
        resume: resume.to_string(),
        load: load.to_string(),
    };
    for (resume, load) in [
        (missing, missing),
        (missing, no_load),
        (no_resume, missing),
        (no_resume, no_load),
    ] {
        assert!(failed(resume, load).session_is_gone(), "{resume}; {load}");
    }
    let others = [
        "ACP_AUTH_REQUIRED: Authentication required",
        "session/load timed out after 60s",
        "agent process exited",
        "Internal error: Resource not found",
    ];
    for other in others {
        for (resume, load) in [
            (missing, other),
            (other, missing),
            (other, other),
            (no_resume, other),
            (other, no_load),
        ] {
            assert!(!failed(resume, load).session_is_gone(), "{resume}; {load}");
        }
    }
    assert_eq!(
        failed("a", "b").to_string(),
        "resume: a; load: b",
        "the log reads as before"
    );
}

#[test]
fn only_an_answer_of_the_agent_may_mean_that_the_session_is_lost() {
    let is_unexplained = |resume: &str, load: &str| {
        let failed = ReopenFailure {
            resume: resume.to_string(),
            load: load.to_string(),
        };
        failed.is_unexplained()
    };
    let refused = "Internal error";
    let no_resume = "agent does not support session/resume";
    let missing = "ACP_RESOURCE_NOT_FOUND: Resource not found";
    assert!(is_unexplained(refused, refused));
    assert!(is_unexplained(no_resume, refused));
    assert!(is_unexplained(missing, refused));
    for other in [
        "session/load timed out after 60s",
        "agent thread is no longer running",
        "agent thread dropped the reply",
        "Incoming transport closed",
        "unknown agent: a-1",
        "ACP_PROVIDER_SESSION_LIMIT: Try again later",
        "ACP_AUTH_REQUIRED: Authentication required",
    ] {
        assert!(!is_unexplained(refused, other), "{other}");
        assert!(!is_unexplained(other, refused), "{other}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_failed_reopen_stops_the_new_agent() {
    use crate::acp::config::AgentConfig;
    use crate::acp::manager::real_loop_tests::{find_python, MOCK_AGENT, TIMEOUT_TEST_LOCK};
    use crate::acp::{AcpManager, SpawnScope};

    let Some(python) = find_python() else {
        return;
    };
    let _serial = TIMEOUT_TEST_LOCK.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let script = dir.path().join("mock_agent.py");
    std::fs::write(&script, MOCK_AGENT).unwrap();
    let acp = AcpManager::new(Vec::new());
    // Without `MOCK_RESUME_OK` the mock agent refuses every reopen.
    let config = AgentConfig {
        config_id: None,
        name: "mock".to_string(),
        command: python.to_string(),
        args: vec!["-u".to_string(), script.to_string_lossy().to_string()],
        env: HashMap::new(),
        allow_terminal: false,
    };
    let old = acp
        .spawn_with_command_id(config, None, SpawnScope::default())
        .await
        .unwrap()
        .agent_id;
    let chat = acp
        .new_session(&old, dir.path().to_string_lossy().to_string(), Vec::new())
        .await
        .unwrap()
        .session_id;
    assert!(acp.launch_recipe(&chat).is_some());

    let moving = acp.begin_host_move(&chat).await;
    let moved = super::relaunch(&acp, &moving, &chat, Some(&old), "test").await;
    drop(moving);
    let Err(reason) = moved else {
        panic!("the reopen was refused");
    };
    assert!(reason.contains("reopen reached the agent"), "{reason}");
    assert!(acp.list_agents().is_empty(), "{:?}", acp.list_agents());
}
