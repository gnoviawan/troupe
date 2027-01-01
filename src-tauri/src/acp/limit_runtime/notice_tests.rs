use super::*;
use crate::acp::claude_limit::schedule::Retry;
use crate::web::prompt_turn::PromptTurnError;

const DAY: i64 = 24 * 60 * 60;

fn waits() -> ScheduledResume {
    ScheduledResume {
        session_id: "s1".to_string(),
        project_id: "p1".to_string(),
        at: 1_000,
        account_id: Some("a1".to_string()),
        window: None,
        turn_mark: 7,
        retry: None,
    }
}

fn step(resume: ScheduledResume, why: NotTaken, now: i64) -> NextStep {
    next_step(resume, "Go on".to_string(), why, now)
}

fn why(error: PromptTurnError) -> NotTaken {
    not_taken(error, &SessionId("s1".to_string()), "codex-limit")
}

#[test]
fn a_busy_chat_is_tried_for_a_day_with_the_same_words() {
    let mut resume = waits();
    let mut now = 1_010;
    let mut pauses = Vec::new();
    while let NextStep::TryAgain(next) = step(resume.clone(), NotTaken::Later, now) {
        assert_eq!(next.turn_mark, 7);
        assert_eq!(next.account_id, None);
        assert_eq!(next.retry.as_ref().unwrap().notice, "Go on");
        pauses.push(next.at - now);
        now = next.at;
        resume = next;
    }
    assert_eq!(pauses[..8], [5, 10, 20, 40, 80, 160, 300, 300]);
    assert!((1_010 + DAY..1_010 + DAY + 300).contains(&now), "{now}");
    let NextStep::Failed(reason) = step(resume, NotTaken::Later, now) else {
        panic!("it is tried longer than a day");
    };
    assert!(reason.starts_with("This chat was busy for a whole day"));
}

#[test]
fn only_what_may_pass_is_tried_again() {
    let busy = PromptTurnError::Failed("ACP_TURN_IN_PROGRESS: session s1".to_string());
    assert_eq!(why(busy), NotTaken::Later);
    assert_eq!(why(PromptTurnError::NotOwned), NotTaken::Later);
    assert_eq!(why(PromptTurnError::Stopped), NotTaken::Stopped);
    assert_eq!(step(waits(), NotTaken::Stopped, 1_010), NextStep::Cancelled);

    let paused = PausedTurn::Crew {
        member: "nina".to_string(),
        until: 5,
    };
    let words = "Your crew is paused. Resume it, then send a message to continue.".to_string();
    let refused = why(PromptTurnError::Paused(paused));
    assert_eq!(refused, NotTaken::Refused(words.clone()));
    assert_eq!(step(waits(), refused, 1_010), NextStep::Failed(words));
}

/// What the agent said is for the log.
#[test]
fn a_person_does_not_read_the_error_of_an_agent() {
    let NotTaken::Refused(reason) = why(PromptTurnError::Failed("code -32603".to_string())) else {
        panic!("it is tried again");
    };
    assert!(!reason.contains("32603"), "{reason}");
}

#[test]
fn a_retry_is_on_disk_as_the_resume_is() {
    let retry = Retry {
        tries: 1,
        until: 2_000,
        notice: "Go on".to_string(),
    };
    let resume = ScheduledResume {
        turn_mark: 0,
        retry: Some(retry),
        ..waits()
    };
    let saved = serde_json::to_value(&resume).unwrap();
    assert_eq!(
        saved["retry"],
        serde_json::json!({ "tries": 1, "until": 2_000, "notice": "Go on" })
    );
    let read: ScheduledResume = serde_json::from_value(saved).unwrap();
    assert_eq!(read, resume);
}
