use std::collections::HashMap;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use super::{
    candidates, decide, Candidate, ChatHolder, IgnoreReason, LimitContext, LimitDecision,
    ResumePlan,
};
use crate::acp::antigravity_accounts::{AntigravityAccountView, AntigravityAccountsSnapshot};

fn at(secs: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(secs)
}

fn account(id: &str, signed_in: Option<bool>) -> AntigravityAccountView {
    AntigravityAccountView {
        id: id.to_string(),
        name: id.to_string(),
        builtin: id == "default",
        signed_in,
    }
}

#[test]
fn a_chat_at_its_limit_switches_or_waits_for_the_reset() {
    let now = at(1_000);
    let limited = HashMap::from([("spare".to_string(), at(9_000))]);
    let switch = decide(&LimitContext {
        agent_account: "work",
        chat_account: "work",
        auto_switch: true,
        candidates: &["spare".to_string()],
        limited_until: &HashMap::new(),
        resets_at: Some(at(5_000)),
        now,
    });
    assert_eq!(
        switch,
        LimitDecision::Switch {
            to: "spare".to_string()
        }
    );
    let wait = decide(&LimitContext {
        agent_account: "work",
        chat_account: "work",
        auto_switch: true,
        candidates: &["spare".to_string()],
        limited_until: &limited,
        resets_at: Some(at(5_000)),
        now,
    });
    assert_eq!(wait, LimitDecision::ResumeAt { at: at(5_000) });
    let off = decide(&LimitContext {
        agent_account: "work",
        chat_account: "work",
        auto_switch: false,
        candidates: &["spare".to_string()],
        limited_until: &HashMap::new(),
        resets_at: Some(at(5_000)),
        now,
    });
    assert_eq!(
        off,
        LimitDecision::Ignore {
            reason: IgnoreReason::AutoSwitchOff
        }
    );
    let restart = decide(&LimitContext {
        agent_account: "work",
        chat_account: "spare",
        auto_switch: false,
        candidates: &[],
        limited_until: &HashMap::new(),
        resets_at: None,
        now,
    });
    assert_eq!(restart, LimitDecision::Restart);
    assert_eq!(
        super::plan_resume(ChatHolder::Nobody, Some("work"), Some("work")),
        ResumePlan::Start
    );
    let _ = Candidate {
        account_id: "spare".to_string(),
        ready: true,
        percent: Some(10.0),
    };
}

fn snapshot_of(profiles: Vec<AntigravityAccountView>) -> AntigravityAccountsSnapshot {
    AntigravityAccountsSnapshot {
        profiles,
        default_account_id: "default".to_string(),
        project_profiles: HashMap::new().into_iter().collect(),
        chat_profiles: HashMap::new().into_iter().collect(),
        auto_switch: true,
    }
}

#[test]
fn the_signed_in_accounts_rank_in_list_order() {
    let snapshot = snapshot_of(vec![
        account("default", Some(false)),
        account("work", Some(true)),
        account("unknown", None),
        account("spare", Some(true)),
        account("side", Some(true)),
    ]);
    let all = candidates(&snapshot, Some("work"));
    let ready: Vec<(&str, bool, Option<f64>)> = all
        .iter()
        .map(|c| (c.account_id.as_str(), c.ready, c.percent))
        .collect();
    assert_eq!(
        ready,
        vec![
            ("default", false, None),
            ("unknown", false, None),
            ("spare", true, None),
            ("side", true, None),
        ]
    );
    assert_eq!(
        super::rank_alternatives(&all),
        vec!["spare".to_string(), "side".to_string()]
    );
}

#[test]
fn a_worker_chat_prefers_its_callers_account_then_the_least_loaded() {
    let now = at(1_000);
    let snapshot = snapshot_of(vec![
        account("default", Some(false)),
        account("work", Some(true)),
        account("spare", Some(true)),
        account("side", Some(true)),
    ]);
    let all = candidates(&snapshot, None);
    let load = HashMap::from([
        ("work".to_string(), 3),
        ("spare".to_string(), 2),
        ("side".to_string(), 1),
    ]);
    let pick = |caller, limited: &HashMap<String, SystemTime>, now| {
        super::worker_account(&all, Some(caller), limited, &load, now)
    };
    assert_eq!(pick("work", &HashMap::new(), now), Some("work".to_string()));
    assert_eq!(
        pick("default", &HashMap::new(), now),
        Some("side".to_string())
    );
    let work_limited = HashMap::from([("work".to_string(), at(9_000))]);
    assert_eq!(pick("work", &work_limited, now), Some("side".to_string()));
    assert_eq!(
        pick("work", &work_limited, at(9_000)),
        Some("work".to_string())
    );
    assert_eq!(
        super::worker_account(&all, Some("work"), &work_limited, &HashMap::new(), now),
        Some("spare".to_string()),
        "a tie keeps list order"
    );
    let all_limited = HashMap::from([
        ("work".to_string(), at(9_000)),
        ("spare".to_string(), at(9_000)),
        ("side".to_string(), at(9_000)),
    ]);
    assert_eq!(pick("work", &all_limited, now), None);
}

#[test]
fn a_past_reset_is_unknown_and_a_near_one_waits_the_minimum() {
    let now = at(1_000);
    let wait = Duration::from_secs(60);
    let decide_at = |resets_at| {
        super::decide_waiting(
            &LimitContext {
                agent_account: "work",
                chat_account: "work",
                auto_switch: true,
                candidates: &[],
                limited_until: &HashMap::new(),
                resets_at: Some(resets_at),
                now,
            },
            wait,
        )
    };
    let unknown = LimitDecision::Ignore {
        reason: IgnoreReason::NoRoom,
    };
    assert_eq!(decide_at(at(0)), unknown);
    assert_eq!(decide_at(now), unknown);
    assert_eq!(
        decide_at(at(1_005)),
        LimitDecision::ResumeAt { at: at(1_060) }
    );
    assert_eq!(
        decide_at(at(5_000)),
        LimitDecision::ResumeAt { at: at(5_000) }
    );
}

#[test]
fn a_chat_at_its_limit_moves_to_the_next_account_in_list_order() {
    let now = at(1_000);
    let snapshot = snapshot_of(vec![
        account("default", Some(true)),
        account("work", Some(true)),
        account("spare", Some(true)),
    ]);
    let ranked = super::rank_alternatives(&candidates(&snapshot, Some("work")));
    let decide_at = |limited_until: &HashMap<String, SystemTime>, resets_at| {
        decide(&LimitContext {
            agent_account: "work",
            chat_account: "work",
            auto_switch: true,
            candidates: &ranked,
            limited_until,
            resets_at,
            now,
        })
    };
    let work_limited = HashMap::from([("work".to_string(), at(9_000))]);
    assert_eq!(
        decide_at(&work_limited, None),
        LimitDecision::Switch {
            to: "default".to_string()
        }
    );
    let default_limited = HashMap::from([
        ("work".to_string(), at(9_000)),
        ("default".to_string(), at(9_000)),
    ]);
    assert_eq!(
        decide_at(&default_limited, None),
        LimitDecision::Switch {
            to: "spare".to_string()
        }
    );
    let all_limited = HashMap::from([
        ("work".to_string(), at(9_000)),
        ("default".to_string(), at(9_000)),
        ("spare".to_string(), at(9_000)),
    ]);
    assert_eq!(
        decide_at(&all_limited, Some(at(5_000))),
        LimitDecision::ResumeAt { at: at(5_000) }
    );
    assert_eq!(
        decide_at(&all_limited, None),
        LimitDecision::Ignore {
            reason: IgnoreReason::NoRoom
        }
    );
}
