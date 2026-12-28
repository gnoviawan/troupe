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
