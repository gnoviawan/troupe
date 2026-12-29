//! What a group's routine has in common with a member's, and what is only its
//! own: who owns it, what it may hold, and what its run says.

use std::sync::Arc;

use serde_json::{json, Value};

use super::engine::{MemberChats, RoutinePostError, RoutineTurn};
use super::model::{Automation, Isolation, IssueCode, Run, RunStatus, RunTrigger, Schedule};
use super::routines::{answers_of, CrewRoutine, RoutineDraft, RoutineRef, MAX_ROUTINES_PER_OWNER};
use super::scope::{Owner, Scope};
use super::service::{AutomationService, ServiceError};
use super::test_support::{
    hourly, no_history, run_settled, test_engine_with_chats, FakeChats, TestEngine,
};
use crate::crew::model::MemberId;

const HOUR: i64 = 3_600_000;

fn shop() -> Owner {
    Owner::Group("shop".to_string())
}

fn member(id: &str) -> Owner {
    Owner::Member(MemberId::parse(id).unwrap())
}

struct Host {
    te: TestEngine,
    service: AutomationService,
    chats: Arc<FakeChats>,
}

fn host(reply: Option<Result<RoutineTurn, RoutinePostError>>) -> Host {
    let chats = FakeChats::answering(reply);
    let posted: Arc<dyn MemberChats> = chats.clone();
    let te = test_engine_with_chats(Some(posted));
    Host {
        service: AutomationService::new(te.engine.clone(), no_history()),
        te,
        chats,
    }
}

fn answered() -> Option<Result<RoutineTurn, RoutinePostError>> {
    Some(Ok(RoutineTurn {
        chat_id: "ana-shop".to_string(),
        summary: Some("The plan is ready.".to_string()),
    }))
}

impl Host {
    fn save(&self, owner: Owner, draft: RoutineDraft) -> Automation {
        let saved = self.service.save_routine(owner, None, draft, Some(true));
        saved.unwrap()
    }

    async fn runs(&self, routine: &Automation, trigger: RunTrigger) -> Run {
        let run = self.te.engine.start_run(routine, trigger, HOUR).unwrap();
        run_settled(&self.te.store, &run.id).await
    }
}

#[test]
fn a_groups_key_is_no_members_and_no_projects() {
    assert_eq!(shop().key(), "crew:group:shop");
    assert_eq!(Owner::of("crew:group:shop"), Some(shop()));
    // A member may be called so. Its key has no second colon.
    assert_eq!(Owner::of("crew:group"), Some(member("group")));
    for key in ["crew:group:shop", "crew:group:", "crew:group:../etc"] {
        assert!(Scope::is_crews(key), "{key}");
        assert_eq!(Scope::member(key), None, "{key}");
    }
    assert_eq!(Owner::of("crew:group:"), None);
    assert_eq!(Owner::of("crew:group:../etc"), None);
    assert!(!Scope::is_crews("p1"));
}

#[test]
fn a_group_may_have_what_a_member_may_but_no_app_that_starts_it() {
    let host = host(answered());
    let mail: super::routines::RoutineWhen = serde_json::from_value(json!({
        "kind": "app_items", "server_id": "srv-mail", "tool": "search_mail", "arguments": [],
        "items": "{{result.messages}}", "key": "{{item.id}}", "every_ms": 300_000
    }))
    .unwrap();
    let draft = RoutineDraft {
        when: mail,
        ..hourly("Mail", "hi")
    };
    let refused = host.service.save_routine(shop(), None, draft, Some(false));
    let Err(ServiceError::HasIssues(issues)) = refused else {
        panic!("a group has no apps: {refused:?}");
    };
    assert_eq!(issues[0].code, IssueCode::EventOutsideCrew);

    let mut worktree = host.save(shop(), hourly("Plan", "hi"));
    assert!(super::graph::validate(&worktree).is_empty());
    worktree.isolation = Isolation::WorktreePerRun;
    assert!(super::graph::validate(&worktree)
        .iter()
        .any(|issue| issue.code == IssueCode::WorktreeInRoutine));
}

#[tokio::test]
async fn a_run_goes_to_the_group_and_says_whose_it_is() {
    let host = host(answered());
    let draft = RoutineDraft {
        answers: Some("ben".to_string()),
        ..hourly("Plan", "It is {{trigger.scheduled_for}}.")
    };
    let routine = host.save(shop(), draft);
    let run = host.runs(&routine, RunTrigger::Scheduled).await;
    assert_eq!((run.status, run.stop_reason), (RunStatus::Succeeded, None));
    {
        let to = host.chats.to_groups.lock();
        assert_eq!(to.len(), 1);
        assert_eq!(
            (to[0].group_id.as_str(), &to[0].answers),
            ("shop", &Some("ben".to_string()))
        );
        let posts = host.chats.posts.lock();
        assert_eq!(
            (posts[0].1.run_id.clone(), posts[0].1.routine_name.as_str()),
            (run.id, "Plan")
        );
        assert!(!posts[0].1.text.contains("{{"), "{}", posts[0].1.text);
    }

    let stored = host.service.routine(&routine.id).unwrap();
    let wire = serde_json::to_value(CrewRoutine::of(&stored, None, HOUR).unwrap()).unwrap();
    assert_eq!(
        (&wire["groupId"], &wire["answers"]),
        (&json!("shop"), &json!("ben"))
    );
    assert_eq!(wire.get("memberId"), None);
    let runs = host.service.routine_runs(Some(&shop()), None, None, 20);
    let run: Value = serde_json::to_value(&runs.unwrap()[0]).unwrap();
    assert_eq!(
        (&run["groupId"], &run["chatId"]),
        (&json!("shop"), &json!("ana-shop"))
    );
    assert_eq!(
        (run.get("memberId"), &run["summary"]),
        (None, &json!("The plan is ready."))
    );

    // Saved again without somebody, it is up to the group.
    let change = Some(RoutineRef {
        id: stored.id,
        base_revision: stored.revision,
    });
    let saved = host
        .service
        .save_routine(shop(), change, hourly("Plan", "hi"), None);
    assert_eq!(answers_of(&saved.unwrap()), None);
}

#[tokio::test]
async fn a_group_that_cannot_answer_ends_the_run_with_its_reason() {
    let failed = |reason: &str| RoutinePostError::Failed(reason.to_string());
    for (error, status, reason) in [
        (RoutinePostError::Archived, RunStatus::Skipped, "archived"),
        (RoutinePostError::Paused, RunStatus::Skipped, "paused"),
        (
            RoutinePostError::NobodyAnswers,
            RunStatus::Failed,
            "nobody_answers",
        ),
        (failed("turn_failed"), RunStatus::Failed, "turn_failed"),
    ] {
        let host = host(Some(Err(error)));
        let routine = host.save(shop(), hourly("Plan", "hi"));
        let run = host.runs(&routine, RunTrigger::Scheduled).await;
        assert_eq!(
            (run.status, run.stop_reason.as_deref()),
            (status, Some(reason))
        );
    }

    // Nothing runs a one-time routine again, so its lost slot shows.
    let host = host(Some(Err(RoutinePostError::Archived)));
    let once = RoutineDraft {
        when: Schedule::At { at: HOUR }.into(),
        ..hourly("Once", "hi")
    };
    let routine = host.save(shop(), once);
    host.te.clock.set(HOUR);
    host.te.engine.tick();
    let run = host.te.store.list_runs(&routine.id, 10).unwrap().remove(0);
    let run = run_settled(&host.te.store, &run.id).await;
    assert_eq!(
        (run.status, run.stop_reason.as_deref()),
        (RunStatus::Failed, Some("archived"))
    );
}

#[tokio::test]
async fn each_owner_has_its_own_routines() {
    let host = host(None);
    let group = member("group");
    let other = Owner::Group("shop-2".to_string());
    for n in 0..MAX_ROUTINES_PER_OWNER {
        host.save(shop(), hourly(&format!("R{n}"), "hi"));
    }
    let full = host
        .service
        .save_routine(shop(), None, hourly("More", "hi"), None);
    assert!(matches!(full, Err(ServiceError::InvalidInput(_))));
    let kept = [
        host.save(group.clone(), hourly("Digest", "hi")),
        host.save(other.clone(), hourly("Plan", "hi")),
    ];

    let of_shop = host.te.store.list(Some(&shop().key())).unwrap();
    let change = Some(RoutineRef {
        id: of_shop[0].id.clone(),
        base_revision: of_shop[0].revision,
    });
    let taken = host
        .service
        .save_routine(other, change, hourly("Mine", "hi"), None);
    assert!(matches!(taken, Err(ServiceError::NotFound(_))));

    let run = host.service.run_routine_now(&of_shop[0].id, None).unwrap();
    let deleted = host.service.delete_routines_of(&shop(), u64::MAX).unwrap();
    assert_eq!(deleted, MAX_ROUTINES_PER_OWNER);
    let run = run_settled(&host.te.store, &run.run_id).await;
    assert_eq!(run.status, RunStatus::Cancelled);
    let mut left = host.service.routines().unwrap();
    left.sort_by(|a, b| a.name.cmp(&b.name));
    assert_eq!(left, kept);
    // Letting the member called "group" go takes none of a group's.
    host.service.delete_routines_of(&group, u64::MAX).unwrap();
    assert_eq!(host.service.routines().unwrap(), kept[1..]);
}
