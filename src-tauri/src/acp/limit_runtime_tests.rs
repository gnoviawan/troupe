use std::collections::HashMap;
use std::time::{Duration, SystemTime};

use super::roomiest_account;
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

#[derive(serde::Deserialize)]
struct Resume {
    #[serde(default, deserialize_with = "super::resume_at")]
    at: Option<u64>,
}

fn resume_at(payload: serde_json::Value) -> Result<Option<u64>, String> {
    serde_json::from_value::<Resume>(payload)
        .map(|resume| resume.at)
        .map_err(|error| error.to_string())
}

#[test]
fn a_resume_time_may_be_an_integer_or_a_whole_float() {
    use serde_json::json;
    assert_eq!(resume_at(json!({})), Ok(None));
    assert_eq!(resume_at(json!({ "at": null })), Ok(None));
    assert_eq!(
        resume_at(json!({ "at": 1_800_000_000_000_u64 })),
        Ok(Some(1_800_000_000_000))
    );
    assert_eq!(
        resume_at(json!({ "at": Some(1_800_000_000_000.0_f64) })),
        Ok(Some(1_800_000_000_000))
    );
    assert_eq!(resume_at(json!({ "at": u64::MAX })), Ok(Some(u64::MAX)));
    let text: Resume = serde_json::from_str(r#"{"at":1800000000000.0}"#).unwrap();
    assert_eq!(text.at, Some(1_800_000_000_000));
}

#[test]
fn other_resume_times_are_refused() {
    use serde_json::json;
    for at in [
        json!(1.5),
        json!(-1),
        json!(-1.0),
        json!(1e30),
        json!("1800000000000"),
        json!(true),
    ] {
        assert!(resume_at(json!({ "at": at })).is_err(), "{at}");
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
