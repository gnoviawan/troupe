//! Members' scope keys, what a routine may contain, and the routine calls of
//! the service.

use std::sync::Arc;

use serde_json::{json, Value};

use super::engine::{MemberChats, RoutinePostError};
use super::model::{
    Automation, AutomationId, Graph, Isolation, IssueCode, Layout, NodeId, RunId, RunStatus,
    RunTrigger, Schedule, Trigger,
};
use super::routines::{
    upcoming, CrewRoutine, RoutineDraft, RoutineRef, MAX_ROUTINES_PER_OWNER,
    MAX_ROUTINE_MESSAGE_BYTES, MAX_ROUTINE_NAME_CHARS,
};
use super::scope::{Missed, Owner, Scope};
use super::service::{AutomationService, ServiceError};
use super::store::AutomationStore;
use super::test_support::{
    hourly, no_history, ops, run_settled, test_engine_with_chats, FakeChats, FakeClock, TestEngine,
};
use crate::crew::model::MemberId;
use troupe_protocol::ws::CrewNoteFrom;

const HOUR: i64 = 3_600_000;

fn ana() -> MemberId {
    MemberId::parse("ana").unwrap()
}

struct Host {
    service: AutomationService,
    clock: Arc<FakeClock>,
    store: Arc<AutomationStore>,
}

fn host(chats: Arc<FakeChats>) -> Host {
    let chats: Arc<dyn MemberChats> = chats;
    let TestEngine {
        engine,
        clock,
        store,
        ..
    } = test_engine_with_chats(Some(chats));
    Host {
        service: AutomationService::new(engine, no_history()),
        clock,
        store,
    }
}

fn change(routine: &Automation) -> Option<RoutineRef> {
    Some(RoutineRef {
        id: routine.id.clone(),
        base_revision: routine.revision,
    })
}

#[test]
fn a_scope_key_reads_back_as_its_member() {
    assert_eq!(Scope::member_key(&ana()), "crew:ana");
    assert_eq!(Scope::parse("crew:ana"), Scope::Crew(Owner::Member(ana())));
    for project in ["p1", "", "crew:", "crew:../etc", "Crew:ana", "my-crew:ana"] {
        assert_eq!(Scope::parse(project), Scope::Project(project.to_string()));
        assert_eq!(Scope::member(project), None);
    }
}

#[test]
fn a_project_automation_cannot_enter_a_member_scope_or_hold_a_chat_node() {
    let host = host(FakeChats::delivering());
    assert!(matches!(
        host.service.create("crew:ana", "Digest"),
        Err(ServiceError::InvalidInput(_))
    ));
    let draft = host.service.create("p1", "Digest").unwrap();
    let chat = ops(json!([{ "op": "add_node", "node": {
        "id": "chat", "label": "Message", "spec": { "kind": "chat", "message": "hi" } } }]));
    assert!(matches!(
        host.service.apply_ops(&draft.id, 1, &chat),
        Err(ServiceError::InvalidInput(_))
    ));
}

fn issues(project: &str, spec: Value) -> Vec<IssueCode> {
    let mut automation = Automation::new(project.into(), "test".into(), 1_000);
    automation.graph = serde_json::from_value::<Graph>(json!({
        "nodes": [{ "id": "n", "label": "n", "spec": spec }],
        "edges": [{ "from": "trigger", "port": "out", "to": "n" }]
    }))
    .unwrap();
    super::graph::validate(&automation)
        .into_iter()
        .map(|issue| issue.code)
        .collect()
}

#[test]
fn a_routine_holds_only_nodes_that_keep_the_members_role() {
    let chat = json!({ "kind": "chat", "message": "hi" });
    assert!(issues("crew:ana", chat.clone()).is_empty());
    assert_eq!(issues("p1", chat), vec![IssueCode::ChatOutsideCrew]);
    for timeout_ms in [59_999_u64, 86_400_001] {
        let spec = json!({ "kind": "chat", "message": "hi", "timeout_ms": timeout_ms });
        assert_eq!(
            issues("crew:ana", spec),
            vec![IssueCode::ChatTimeoutOutOfRange]
        );
    }
    for spec in [
        json!({ "kind": "agent", "agent_id": "claude", "prompt": "hi",
                "output_schema": { "type": "string" }, "timeout_ms": 60_000, "max_attempts": 1 }),
        json!({ "kind": "http", "method": "GET", "url": "https://a.example/x", "headers": [],
                "allowed_hosts": ["a.example"] }),
    ] {
        assert!(!issues("p1", spec.clone()).contains(&IssueCode::NodeNotAllowedInRoutine));
        assert!(issues("crew:ana", spec).contains(&IssueCode::NodeNotAllowedInRoutine));
    }

    let mut worktree = Automation::new("crew:ana".into(), "test".into(), 1_000);
    worktree.isolation = Isolation::WorktreePerRun;
    assert!(super::graph::validate(&worktree)
        .iter()
        .any(|issue| issue.code == IssueCode::WorktreeInRoutine));
}

#[test]
fn a_persons_save_approves_and_arms_the_routine() {
    let host = host(FakeChats::delivering());
    let saved = host
        .service
        .save_routine(&ana(), None, hourly(" Digest ", " Sum up my inbox. "), Some(true))
        .unwrap();
    assert_eq!(saved.project_id, "crew:ana");
    assert_eq!(saved.approved_revision, Some(saved.revision));
    assert_eq!(saved.next_run_at, Some(HOUR));

    let view = CrewRoutine::of(&saved, Some("Ana"), 1_000).unwrap();
    assert_eq!((view.name.as_str(), view.owner.id()), ("Digest", "ana"));
    assert_eq!(view.message, "Sum up my inbox.");
    assert!(view.armed && view.enabled && !view.proposed);
    assert_eq!(view.proposed_by, None);
    assert_eq!(view.upcoming.len(), 20);

    // Off: kept, not armed, no slots shown.
    let mut draft = hourly("Digest", "Sum up my inbox.");
    draft.missed = Missed::Skip;
    let off = host
        .service
        .save_routine(&ana(), change(&saved), draft, Some(false))
        .unwrap();
    assert_eq!(off.revision, saved.revision + 1);
    assert_eq!((off.next_run_at, off.missed), (None, Missed::Skip));
    assert_eq!(host.store.get(&off.id).unwrap().unwrap(), off);
    let view = CrewRoutine::of(&off, Some("Ana"), 1_000).unwrap();
    assert!(!view.armed && !view.proposed && view.upcoming.is_empty());
}

#[test]
fn an_edit_without_enabled_keeps_a_routine_on_or_off() {
    let host = host(FakeChats::delivering());
    let service = &host.service;
    let edit = |routine: &Automation, enabled| {
        service
            .save_routine(&ana(), change(routine), hourly("Edited", "hi"), enabled)
            .unwrap()
    };
    let new = service
        .save_routine(&ana(), None, hourly("Digest", "hi"), None)
        .unwrap();
    assert!(new.armed(), "a new routine is on");
    let on = edit(&new, None);
    assert!(on.armed());
    assert_eq!(on.next_run_at, Some(HOUR));

    // Pausing leaves the revision as it is, so the editor is not stale.
    let paused = service.enable_routine(&on.id, false).unwrap();
    assert_eq!(paused.revision, on.revision);
    let kept = edit(&on, None);
    assert_eq!((kept.enabled, kept.next_run_at), (false, None));
    assert_eq!(host.store.get(&kept.id).unwrap().unwrap(), kept);

    // A value that is sent wins, both ways.
    let on = edit(&kept, Some(true));
    assert!(on.armed());
    assert!(!edit(&on, Some(false)).enabled);
}

#[test]
fn a_pause_between_the_read_and_the_write_of_an_edit_is_kept() {
    let host = host(FakeChats::delivering());
    let mut read = host
        .service
        .save_routine(&ana(), None, hourly("Digest", "hi"), None)
        .unwrap();
    let base = read.revision;
    host.service.enable_routine(&read.id, false).unwrap();
    // What the edit read before the pause still says on.
    assert!(read.enabled);
    read.revision += 1;
    let saved = host
        .store
        .save_approved(&read, base, None, 1_000)
        .unwrap();
    assert_eq!((saved.enabled, saved.next_run_at), (false, None));
    assert_eq!(host.store.get(&saved.id).unwrap().unwrap(), saved);
}

#[test]
fn an_edit_without_enabled_does_not_turn_a_proposal_on() {
    let host = host(FakeChats::delivering());
    let proposed = host
        .service
        .create_routine(&ana(), hourly("Digest", "hi"))
        .unwrap();
    assert!(proposed.enabled, "stored on, but waiting for approval");
    let saved = host
        .service
        .save_routine(&ana(), change(&proposed), hourly("Digest", "hello"), None)
        .unwrap();
    assert_eq!((saved.enabled, saved.next_run_at), (false, None));
    assert_eq!(saved.approved_revision, Some(saved.revision));

    let other = host
        .service
        .create_routine(&ana(), hourly("Report", "hi"))
        .unwrap();
    let on = host
        .service
        .save_routine(&ana(), change(&other), hourly("Report", "hi"), Some(true))
        .unwrap();
    assert!(on.armed());
}

#[test]
fn a_past_time_is_refused_only_when_the_edited_routine_ends_up_on() {
    let host = host(FakeChats::delivering());
    let once = |at| RoutineDraft {
        when: Schedule::At { at }.into(),
        ..hourly("Digest", "hi")
    };
    let on = host
        .service
        .save_routine(&ana(), None, once(2 * HOUR), None)
        .unwrap();
    host.clock.set(HOUR);
    in_the_past(
        host.service
            .save_routine(&ana(), change(&on), once(HOUR), None),
    );
    assert_eq!(host.store.get(&on.id).unwrap().unwrap(), on);

    host.service.enable_routine(&on.id, false).unwrap();
    let off = host
        .service
        .save_routine(&ana(), change(&on), once(HOUR), None)
        .unwrap();
    assert!(!off.enabled);
    in_the_past(
        host.service
            .save_routine(&ana(), change(&off), once(HOUR), Some(true)),
    );
}

#[test]
fn a_save_refuses_a_stale_revision_another_member_and_bad_text() {
    let host = host(FakeChats::delivering());
    let saved = host
        .service
        .save_routine(&ana(), None, hourly("Digest", "hi"), Some(true))
        .unwrap();
    let stale = Some(RoutineRef {
        id: saved.id.clone(),
        base_revision: saved.revision + 1,
    });
    assert!(matches!(
        host.service.save_routine(&ana(), stale, hourly("Digest", "hi"), Some(true)),
        Err(ServiceError::RevisionConflict { current }) if current == saved.revision
    ));
    let ben = MemberId::parse("ben").unwrap();
    assert!(matches!(
        host.service
            .save_routine(&ben, change(&saved), hourly("Digest", "hi"), Some(true)),
        Err(ServiceError::NotFound(_))
    ));
    let long_name = "n".repeat(MAX_ROUTINE_NAME_CHARS + 1);
    let long_message = "m".repeat(MAX_ROUTINE_MESSAGE_BYTES + 1);
    for (name, message) in [
        (" ", "hi"),
        ("two\nlines", "hi"),
        (long_name.as_str(), "hi"),
        ("Digest", "  "),
        ("Digest", long_message.as_str()),
    ] {
        assert!(matches!(
            host.service
                .save_routine(&ana(), None, hourly(name, message), Some(true)),
            Err(ServiceError::InvalidInput(_))
        ));
    }
    let mut broken = hourly("Digest", "hi");
    broken.when = Schedule::Cron {
        expr: "not cron".to_string(),
        timezone: "UTC".to_string(),
    }
    .into();
    assert!(matches!(
        host.service.save_routine(&ana(), None, broken, Some(true)),
        Err(ServiceError::HasIssues(_))
    ));
    assert_eq!(host.service.routines().unwrap(), vec![saved]);
}

#[test]
fn a_member_has_a_limited_number_of_routines() {
    let host = host(FakeChats::delivering());
    for n in 0..MAX_ROUTINES_PER_OWNER {
        host.service
            .save_routine(&ana(), None, hourly(&format!("R{n}"), "hi"), Some(false))
            .unwrap();
    }
    assert!(matches!(
        host.service
            .save_routine(&ana(), None, hourly("One more", "hi"), Some(false)),
        Err(ServiceError::InvalidInput(_))
    ));
}

#[tokio::test]
async fn a_proposal_runs_only_after_its_approval() {
    let host = host(FakeChats::delivering());
    let proposed = host
        .service
        .create_routine(&ana(), hourly("Digest", "hi"))
        .unwrap();
    assert_eq!(
        (proposed.approved_revision, proposed.next_run_at),
        (None, None)
    );
    let view = CrewRoutine::of(&proposed, Some("Ana"), 1_000).unwrap();
    assert!(view.proposed && !view.armed);
    assert_eq!(view.proposed_by.as_deref(), Some("Ana"));
    assert!(matches!(
        host.service.run_routine_now(&proposed.id, None),
        Err(ServiceError::NotApproved)
    ));

    assert!(matches!(
        host.service
            .approve_routine(&proposed.id, proposed.revision + 1, true),
        Err(ServiceError::RevisionConflict { .. })
    ));
    let approved = host
        .service
        .approve_routine(&proposed.id, proposed.revision, true)
        .unwrap();
    assert!(approved.armed());
    assert_eq!(approved.next_run_at, Some(HOUR));
    assert_eq!(approved.revision, proposed.revision + 1);
    assert!(matches!(
        host.service
            .approve_routine(&proposed.id, proposed.revision, false),
        Err(ServiceError::RevisionConflict { current }) if current == approved.revision
    ));
    let off = host
        .service
        .approve_routine(&approved.id, approved.revision, false)
        .unwrap();
    assert_eq!((off.revision, off.armed()), (approved.revision, false));
    let run = host.service.run_routine_now(&approved.id, None).unwrap();
    assert_eq!(
        (run.owner.id(), run.routine_name.as_str(), run.trigger),
        ("ana", "Digest", RunTrigger::Manual)
    );
}

#[tokio::test]
async fn runs_are_listed_newest_first_and_outlive_their_routine() {
    let host = host(FakeChats::delivering());
    let digest = host
        .service
        .save_routine(&ana(), None, hourly("Digest", "hi"), Some(true))
        .unwrap();
    let mut ids = Vec::new();
    for at in [2_000, 3_000, 4_000] {
        host.clock.set(at);
        let run = host.service.run_routine_now(&digest.id, None).unwrap();
        run_settled(&host.store, &run.run_id).await;
        ids.push(run.run_id);
    }
    let listed = |member: Option<&MemberId>, before: Option<i64>, limit| {
        host.service
            .routine_runs(
                member.map(Owner::from).as_ref(),
                None,
                before.map(|at| (at, None)),
                limit,
            )
            .unwrap()
            .into_iter()
            .map(|run| run.run_id)
            .collect::<Vec<_>>()
    };
    let newest_first: Vec<_> = ids.iter().rev().cloned().collect();
    assert_eq!(listed(None, None, 20), newest_first);
    assert_eq!(listed(Some(&ana()), None, 2), newest_first[..2]);
    assert_eq!(listed(None, Some(4_000), 20), newest_first[1..]);
    assert!(listed(Some(&MemberId::parse("ben").unwrap()), None, 20).is_empty());

    // Three routines that started in the same millisecond, two to a page.
    host.clock.set(5_000);
    for name in ["One", "Two", "Three"] {
        let same = host
            .service
            .save_routine(&ana(), None, hourly(name, "hi"), Some(true))
            .unwrap();
        let run = host.service.run_routine_now(&same.id, None).unwrap();
        run_settled(&host.store, &run.run_id).await;
    }
    let mut paged = Vec::new();
    let mut last: Option<(i64, RunId)> = None;
    loop {
        let before = last.as_ref().map(|(at, id)| (*at, Some(id)));
        let page = host.service.routine_runs(None, None, before, 2).unwrap();
        let Some(end) = page.last() else { break };
        last = Some((end.started_at, end.run_id.clone()));
        paged.extend(page.into_iter().map(|run| run.run_id));
    }
    assert_eq!(paged, listed(None, None, 20), "no run is lost or repeated");
    assert_eq!(paged.len(), 6);

    host.service.delete_routine(&digest.id, None).unwrap();
    host.service.delete_routine(&digest.id, None).unwrap();
    let kept = host
        .service
        .routine_runs(None, Some(&digest.id), None, 20)
        .unwrap();
    assert_eq!(kept.len(), 3);
    assert_eq!(kept[0].routine_name, "Digest");
    assert_eq!(kept[0].summary.as_deref(), Some("Sent the digest."));
    assert_eq!(kept[0].chat_id.as_deref(), Some("chat-ana"));
}

#[tokio::test]
async fn letting_a_member_go_deletes_their_routines_and_cancels_the_run() {
    let host = host(FakeChats::answering(None));
    let ben = MemberId::parse("ben").unwrap();
    let running = host
        .service
        .save_routine(&ana(), None, hourly("Digest", "hi"), Some(true))
        .unwrap();
    host.service
        .save_routine(&ana(), None, hourly("Report", "hi"), Some(true))
        .unwrap();
    let kept = host
        .service
        .save_routine(&ben, None, hourly("Digest", "hi"), Some(true))
        .unwrap();
    let run = host.service.run_routine_now(&running.id, None).unwrap();

    assert_eq!(host.service.delete_member_routines(&ana(), u64::MAX).unwrap(), 2);
    let settled = run_settled(&host.store, &run.run_id).await;
    assert_eq!(settled.status, RunStatus::Cancelled);
    assert_eq!(host.service.routines().unwrap(), vec![kept]);
}

#[test]
fn one_routine_that_cannot_be_deleted_does_not_keep_the_rest() {
    let host = host(FakeChats::delivering());
    let mut ids = Vec::new();
    for name in ["One", "Two", "Three"] {
        let saved = host
            .service
            .save_routine(&ana(), None, hourly(name, "hi"), Some(true))
            .unwrap();
        ids.push(saved.id);
    }
    host.store.fail_delete(&ids[0]);
    assert!(matches!(
        host.service.delete_member_routines(&ana(), u64::MAX),
        Err(ServiceError::Internal(_))
    ));
    let left: Vec<_> = host.service.routines().unwrap();
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].id, ids[0]);
}

fn in_the_past<T: std::fmt::Debug>(result: Result<T, ServiceError>) {
    match result {
        Err(ServiceError::HasIssues(issues)) => {
            assert_eq!(issues[0].code, IssueCode::ScheduleInPast);
        }
        other => panic!("a time that passed is refused: {other:?}"),
    }
}

#[tokio::test]
async fn a_one_time_routine_whose_time_passed_cannot_be_turned_on() {
    let host = host(FakeChats::delivering());
    let once = |at| RoutineDraft {
        when: Schedule::At { at }.into(),
        ..hourly("Digest", "hi")
    };
    let proposed = host.service.create_routine(&ana(), once(HOUR)).unwrap();
    host.clock.set(HOUR);
    in_the_past(
        host.service
            .approve_routine(&proposed.id, proposed.revision, true),
    );
    in_the_past(host.service.create_routine(&ana(), once(HOUR)));
    in_the_past(host.service.save_routine(&ana(), None, once(HOUR), Some(true)));
    assert_eq!(host.service.routines().unwrap(), vec![proposed.clone()]);

    // Off, it can still be tried; it is never shown as armed.
    let off = host
        .service
        .approve_routine(&proposed.id, proposed.revision, false)
        .unwrap();
    in_the_past(host.service.enable_routine(&off.id, true));
    host.service.run_routine_now(&off.id, None).unwrap();
    let mut on = off.clone();
    on.enabled = true;
    assert!(!CrewRoutine::of(&on, None, HOUR).unwrap().armed);

    let again = host
        .service
        .save_routine(&ana(), change(&off), once(2 * HOUR), Some(true))
        .unwrap();
    assert_eq!(again.next_run_at, Some(2 * HOUR));
    assert!(CrewRoutine::of(&again, None, HOUR).unwrap().armed);
}

#[tokio::test]
async fn project_calls_do_not_find_a_routine() {
    no_project_call_finds_one_of(Owner::Member(ana())).await;
    no_project_call_finds_one_of(Owner::Group("shop".to_string())).await;
}

async fn no_project_call_finds_one_of(owner: Owner) {
    let host = host(FakeChats::delivering());
    let service = &host.service;
    let saved = service
        .save_routine(owner.clone(), None, hourly("Digest", "hi"), Some(true))
        .unwrap();
    let run = service.run_routine_now(&saved.id, None).unwrap().run_id;
    run_settled(&host.store, &run).await;
    let before = host.store.get(&saved.id).unwrap();
    let second = ops(json!([{ "op": "add_node", "node": {
        "id": "more", "label": "More", "spec": { "kind": "chat", "message": "unseen" } } }]));
    let (id, revision) = (&saved.id, saved.revision);
    for (call, error) in [
        ("get", service.get(id).err()),
        ("ops", service.apply_ops(id, revision, &second).err()),
        ("preview", service.preview_ops(id, revision, &second).err()),
        ("layout", service.set_layout(id, Layout::default()).err()),
        ("rename", service.rename(id, "Other").err()),
        ("enabled", service.set_enabled(id, false).err()),
        ("approve", service.approve(id, revision).err()),
        ("propose", service.propose(id, None).err()),
        ("run", service.run_now(id).err()),
        ("runs", service.list_runs(id, 10).err()),
        ("seen", service.mark_seen(id).err()),
        ("policy", service.policy(id).err()),
        ("delete", service.delete(id).err()),
        ("cancel", service.cancel_run(&run).err()),
        ("steps", service.get_run_steps(&run).err()),
        (
            "approval",
            service
                .decide_approval(&run, &NodeId::parse("chat").unwrap(), true)
                .err(),
        ),
    ] {
        assert!(
            matches!(error, Some(ServiceError::NotFound(_))),
            "{call}: {error:?}"
        );
    }
    assert!(matches!(
        service.list(&owner.key()),
        Err(ServiceError::InvalidInput(_))
    ));
    assert!(matches!(
        service.create(&owner.key(), "Digest"),
        Err(ServiceError::InvalidInput(_))
    ));
    assert_eq!(host.store.get(&saved.id).unwrap(), before);
}

#[tokio::test]
async fn an_automation_that_does_more_than_its_message_is_no_routine_and_never_runs() {
    let chats = FakeChats::delivering();
    let te = test_engine_with_chats(Some(chats.clone() as Arc<dyn MemberChats>));
    let service = AutomationService::new(te.engine.clone(), no_history());
    let saved = service
        .save_routine(&ana(), None, hourly("Digest", "hi"), Some(true))
        .unwrap();
    let mut more = saved.clone();
    more.revision += 1;
    more.graph = serde_json::from_value(json!({
        "nodes": [
            { "id": "chat", "label": "Message", "spec": { "kind": "chat", "message": "hi" } },
            { "id": "more", "label": "More", "spec": { "kind": "chat", "message": "unseen" } }
        ],
        "edges": [
            { "from": "trigger", "port": "out", "to": "chat" },
            { "from": "chat", "port": "out", "to": "more" }
        ]
    }))
    .unwrap();
    let more = te
        .store
        .save_approved(&more, saved.revision, Some(true), 1_000)
        .unwrap();
    assert_eq!(CrewRoutine::of(&more, None, 1_000), None);
    assert!(matches!(
        service.approve_routine(&more.id, more.revision, true),
        Err(ServiceError::NotFound(_))
    ));
    let run = te
        .engine
        .start_run(&more, RunTrigger::Scheduled, HOUR)
        .unwrap();
    let run = run_settled(&te.store, &run.id).await;
    assert_eq!(
        (run.status, run.stop_reason.as_deref()),
        (RunStatus::Failed, Some("not_a_routine"))
    );
    assert!(chats.posts.lock().is_empty());
}

#[tokio::test]
async fn seeing_a_routine_clears_its_unseen_failures() {
    let host = host(FakeChats::answering(Some(Err(
        RoutinePostError::MemberGone,
    ))));
    let saved = host
        .service
        .save_routine(&ana(), None, hourly("Digest", "hi"), Some(true))
        .unwrap();
    let run = host.service.run_routine_now(&saved.id, None).unwrap();
    run_settled(&host.store, &run.run_id).await;
    let failed = host.service.routine(&saved.id).unwrap();
    assert_eq!(failed.unseen_failures, 1);
    let seen = host.service.routine_seen(&saved.id).unwrap();
    assert_eq!(seen.unseen_failures, 0);
    assert_eq!(seen.last_run, failed.last_run, "the failure stays listed");
    assert_eq!(seen.revision, saved.revision);
}

#[test]
fn a_projects_automation_is_no_routine() {
    let host = host(FakeChats::delivering());
    let project = host.service.create("p1", "Digest").unwrap();
    assert!(matches!(
        host.service.routine(&project.id),
        Err(ServiceError::NotFound(_))
    ));
    assert!(matches!(
        host.service.delete_routine(&project.id, None),
        Err(ServiceError::NotFound(_))
    ));
    assert!(host.service.routines().unwrap().is_empty());
    assert_eq!(CrewRoutine::of(&project, None, 1_000), None);
}

#[test]
fn the_next_slots_stop_after_a_week() {
    let day = 24 * HOUR;
    let daily = Schedule::Every {
        every_ms: 86_400_000,
        anchor_ms: 0,
    };
    let expected: Vec<i64> = (1..=7).map(|n| n * day).collect();
    assert_eq!(upcoming(&daily, 0), expected);
    assert_eq!(
        upcoming(&Schedule::At { at: 8 * day }, 0),
        Vec::<i64>::new()
    );
}

#[tokio::test]
async fn running_now_refuses_a_revision_the_caller_has_not_seen() {
    let host = host(FakeChats::delivering());
    let read = host
        .service
        .save_routine(&ana(), None, hourly("Digest", "hi"), Some(true))
        .unwrap();
    let edited = host
        .service
        .save_routine(&ana(), change(&read), hourly("Digest", "new"), None)
        .unwrap();
    assert!(matches!(
        host.service.run_routine_now(&read.id, Some(read.revision)),
        Err(ServiceError::RevisionConflict { current }) if current == edited.revision
    ));
    assert!(host.store.list_runs(&read.id, 10).unwrap().is_empty());
    let run = host
        .service
        .run_routine_now(&read.id, Some(edited.revision))
        .unwrap();
    assert_eq!(run.event_count, None);
    run_settled(&host.store, &run.run_id).await;
}

#[test]
fn an_older_database_reads_as_run_once() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("automations.sqlite");
    {
        let db = rusqlite::Connection::open(&path).unwrap();
        for sql in &super::store::MIGRATIONS[..5] {
            db.execute_batch(sql).unwrap();
        }
        db.pragma_update(None, "user_version", 5).unwrap();
        db.execute_batch(
            r#"INSERT INTO automation (id, project_id, name, revision, enabled, trigger_json,
                   graph_json, isolation, created_at, updated_at)
               VALUES ('auto-old', 'p1', 'Old', 1, 1, '{"kind":"manual"}',
                   '{"nodes":[],"edges":[]}', 'shared_in_root', 1, 1);"#,
        )
        .unwrap();
    }
    let store = AutomationStore::open(&path).unwrap();
    let old = store
        .get(&AutomationId::from("auto-old".to_string()))
        .unwrap()
        .unwrap();
    assert_eq!(old.missed, Missed::RunOnce);
    assert_eq!(old.trigger, Trigger::Manual);
    assert!(serde_json::to_value(&old).unwrap().get("missed").is_none());
}

fn answer(turn: &str) -> CrewNoteFrom {
    let from = json!({ "by": "member", "at": 5, "chatId": "ana-chat", "turnId": turn });
    serde_json::from_value(from).unwrap()
}

#[test]
fn a_routine_keeps_the_answer_it_was_suggested_in() {
    let host = host(FakeChats::delivering());
    let service = &host.service;
    let made = service.create_routine(&ana(), hourly("Digest", "hi"));
    let made = made.unwrap();
    let shown = |routine: &Automation| CrewRoutine::of(routine, None, 1_000).unwrap();
    assert_eq!(shown(&made).from, None);
    assert!(json!(shown(&made)).get("from").is_none());

    service.suggested_in(&made.id, &answer("t-1")).unwrap();
    let linked = service.suggested_in(&made.id, &answer("t-2")).unwrap();
    assert_eq!(json!(shown(&linked))["from"]["turnId"], "t-2");
    assert_eq!(linked.revision, made.revision);

    let on = service.approve_routine(&made.id, made.revision, true);
    let on = on.unwrap();
    assert!(on.armed());
    let edited = service.save_routine(&ana(), change(&on), hourly("Edited", "hi"), None);
    assert_eq!(shown(&edited.unwrap()).from, Some(answer("t-2")));

    service.delete_routine(&made.id, None).unwrap();
    let gone = service.suggested_in(&made.id, &answer("t-3"));
    assert!(matches!(gone, Err(ServiceError::NotFound(_))));
}
