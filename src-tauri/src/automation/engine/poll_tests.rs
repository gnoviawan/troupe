//! When a check starts a run and when it must not, through the real engine
//! against a fake app and fake chats.

use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};

use super::poll::MAX_RUNS_PER_HOUR;
use super::{new_run, RoutinePostError, RoutineTurn, MISSED_REASON};
use crate::automation::events::{read_found, ActiveHours, AppItems, EventTrigger};
use crate::automation::mcp::test_support::{registry, server, tool, FakeMcp};
use crate::automation::mcp::{McpFailure, ToolResponse, ToolSchema};
use crate::automation::model::{Automation, IssueCode, Run, RunStatus, RunTrigger};
use crate::automation::routines::{CrewRoutine, RoutineDraft, RoutineRef, RoutineWhen};
use crate::automation::scope::Missed;
use crate::automation::service::{AutomationService, ServiceError};
use crate::automation::store::{AutomationStore, PollOutcome};
use crate::automation::test_support::{
    hourly, no_history, test_engine_with_apps, FakeChats, TestEngine,
};
use crate::crew::model::MemberId;

/// 2027-01-15 08:00 UTC.
const T0: i64 = 1_800_000_000_000;
const EVERY: i64 = 5 * 60 * 1000;
/// Checks in a day.
const DAY: i64 = 24 * 60 * 60 * 1000 / EVERY;

struct Host {
    te: TestEngine,
    service: AutomationService,
    chats: Arc<FakeChats>,
    app: Arc<FakeMcp>,
}

fn ana() -> MemberId {
    MemberId::parse("ana").unwrap()
}

fn mail_tool(read_only: bool) -> ToolSchema {
    ToolSchema {
        read_only,
        ..tool("search_mail", json!({ "type": "object" }), None)
    }
}

/// A host on `store`; a second one stands in for a restart.
fn host_on(store: Arc<AutomationStore>) -> Host {
    let app = FakeMcp::new();
    app.lists("Mail", Ok(vec![mail_tool(true)]));
    let chats = FakeChats::delivering();
    let te = test_engine_with_apps(
        store,
        chats.clone(),
        registry(vec![server("srv-mail", "Mail")]),
        app.clone(),
    );
    te.clock.set(T0);
    let service = AutomationService::new(te.engine.clone(), no_history());
    Host {
        te,
        service,
        chats,
        app,
    }
}

fn host() -> Host {
    host_on(Arc::new(AutomationStore::open_in_memory().unwrap()))
}

fn source() -> AppItems {
    serde_json::from_value(json!({
        "server_id": "srv-mail", "tool": "search_mail",
        "items": "{{result.messages}}", "key": "{{item.id}}", "every_ms": EVERY
    }))
    .unwrap()
}

/// Another list of the same app.
fn vip() -> AppItems {
    AppItems {
        arguments: serde_json::from_value(json!([{ "name": "in", "value": "vip" }])).unwrap(),
        ..source()
    }
}

fn draft(message: &str, source: AppItems) -> RoutineDraft {
    RoutineDraft {
        name: "New mail".into(),
        message: message.into(),
        when: RoutineWhen::Event(EventTrigger::AppItems(source)),
        missed: Missed::RunOnce,
        answers: None,
    }
}

impl Host {
    fn inbox(&self, ids: &[&str]) {
        self.inbox_of(ids.iter().map(|id| json!({ "id": id })).collect());
    }

    fn inbox_of(&self, messages: Vec<Value>) {
        self.app.answers(
            "search_mail",
            ToolResponse::Complete {
                structured: Some(json!({ "messages": messages })),
                text: String::new(),
                is_error: false,
            },
        );
    }

    fn save(&self, draft: RoutineDraft) -> Automation {
        self.service
            .save_routine(&ana(), None, draft, Some(true))
            .unwrap()
    }

    fn edit(&self, routine: &Automation, draft: RoutineDraft) -> Automation {
        let change = RoutineRef {
            id: routine.id.clone(),
            base_revision: routine.revision,
        };
        self.service
            .save_routine(&ana(), Some(change), draft, None)
            .unwrap()
    }

    /// The tick at the `n`th check, and everything it led to.
    async fn check(&self, n: i64) {
        self.tick(n);
        self.until(|| self.te.engine.tasks.is_empty()).await;
    }

    fn tick(&self, n: i64) {
        self.te.clock.set(T0 + n * EVERY);
        self.te.engine.tick();
    }

    async fn until(&self, done: impl Fn() -> bool) {
        for _ in 0..1_500 {
            if done() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("it never came to that");
    }

    /// Returns while the app is still answering the `n`th check.
    async fn while_asked(&self, n: i64) {
        *self.app.call_delay.lock() = Some(Duration::from_secs(1));
        let before = self.calls();
        self.tick(n);
        self.until(|| self.calls() > before).await;
        *self.app.call_delay.lock() = None;
    }

    /// Oldest first.
    fn runs(&self, routine: &Automation) -> Vec<Run> {
        let mut runs = self.te.store.list_runs(&routine.id, 100).unwrap();
        runs.sort_by_key(|run| run.started_at);
        runs
    }

    /// The item ids of each run.
    fn fired(&self, routine: &Automation) -> Vec<Vec<String>> {
        self.runs(routine)
            .iter()
            .filter(|run| run.status == RunStatus::Succeeded)
            .map(|run| {
                let items = &run.event.as_ref().unwrap().items;
                items
                    .iter()
                    .map(|item| item["id"].as_str().unwrap().to_string())
                    .collect()
            })
            .collect()
    }

    fn calls(&self) -> usize {
        self.app.calls.lock().len()
    }

    fn view(&self, routine: &Automation) -> CrewRoutine {
        let now = self.te.engine.now_ms();
        let stored = self.service.routine(&routine.id).unwrap();
        self.service
            .with_events(CrewRoutine::of(&stored, None, now).unwrap(), &stored)
    }
}

#[tokio::test]
async fn turning_on_fires_for_nothing_and_a_new_item_fires_once() {
    let host = host();
    host.inbox(&["a", "b"]);
    let routine = host.save(draft("Answer it.", source()));
    assert_eq!(routine.next_run_at, Some(T0), "the first check is due now");
    host.check(0).await;
    assert_eq!((host.runs(&routine).len(), host.calls()), (0, 1));

    host.inbox(&["c", "a", "b"]);
    host.check(1).await;
    host.check(2).await;
    let runs = host.runs(&routine);
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].trigger, RunTrigger::Event);
    assert_eq!(runs[0].conversation_id.as_deref(), Some("chat-ana"));
    assert_eq!(host.fired(&routine), [["c"]]);
    {
        let posts = host.chats.posts.lock();
        assert_eq!(posts.len(), 1);
        let text = &posts[0].1.text;
        assert!(
            text.starts_with("Answer it.\n\nWhat arrived (1)."),
            "{text}"
        );
        assert!(text.contains(r#"{"id":"c"}"#), "{text}");
    }

    let view = host.view(&routine);
    assert_eq!((view.events_today, view.failing), (Some(1), Some(false)));
    assert!(view.upcoming.is_empty());
    assert!(view.when_label.contains("Mail"), "{}", view.when_label);
    let listed = host.service.routine_runs(None, None, None, 10).unwrap();
    assert_eq!(listed[0].event_count, Some(1));

    // By hand the member gets the message and no items.
    host.service.run_routine_now(&routine.id, None).unwrap();
    host.check(2).await;
    assert_eq!(host.chats.posts.lock()[1].1.text, "Answer it.");
}

#[tokio::test]
async fn a_restart_and_an_edit_of_the_message_keep_what_was_seen() {
    let first = host();
    first.inbox(&["a"]);
    let routine = first.save(draft("Answer it.", source()));
    first.check(0).await;
    first.inbox(&["b", "a"]);
    first.check(1).await;

    let host = host_on(first.te.store.clone());
    host.inbox(&["b", "a"]);
    host.check(2).await;
    assert_eq!(host.fired(&routine), [["b"]]);

    // What arrives around the edit is neither lost nor told twice.
    host.inbox(&["c", "b", "a"]);
    let edited = host.edit(&routine, draft("Answer it kindly.", source()));
    host.check(3).await;
    host.check(4).await;
    assert_eq!(host.fired(&edited), [["b"], ["c"]]);
}

#[tokio::test]
async fn turning_on_again_or_watching_something_else_starts_over() {
    let host = host();
    host.inbox(&["a"]);
    let routine = host.save(draft("Answer it.", source()));
    host.check(0).await;
    host.service.enable_routine(&routine.id, false).unwrap();
    host.inbox(&["b", "a"]);
    host.check(1).await;
    assert_eq!(host.calls(), 1, "a routine that is off checks nothing");
    host.service.enable_routine(&routine.id, true).unwrap();
    host.check(2).await;
    assert!(host.runs(&routine).is_empty());

    host.inbox(&["x"]);
    host.edit(&routine, draft("Answer it.", vip()));
    host.check(3).await;
    assert!(host.runs(&routine).is_empty());
    host.inbox(&["y", "x"]);
    host.check(4).await;
    assert_eq!(host.fired(&routine), [["y"]]);
}

#[tokio::test]
async fn failed_checks_show_once_and_lose_nothing() {
    let host = host();
    host.inbox(&["a"]);
    let routine = host.save(draft("Answer it.", source()));
    host.check(0).await;
    host.app
        .lists("Mail", Err(McpFailure::Unavailable("down".into())));
    host.check(1).await;
    host.check(2).await;
    let runs = host.runs(&routine);
    assert_eq!(runs.len(), 1, "a second failure records no run");
    assert_eq!(
        (runs[0].status, runs[0].stop_reason.as_deref()),
        (RunStatus::Failed, Some("app_unavailable: Mail"))
    );
    assert_eq!(host.view(&routine).failing, Some(true));
    let failing = host.service.routine(&routine.id).unwrap();
    assert_eq!(
        (failing.unseen_failures, failing.consecutive_errors),
        (1, 2)
    );

    // A list that cannot be read is a failure too, not an empty list.
    host.app.lists("Mail", Ok(vec![mail_tool(true)]));
    host.inbox_of(vec![json!({ "subject": "no id" })]);
    host.check(3).await;
    assert_eq!(host.runs(&routine).len(), 1);

    host.inbox(&["b", "a"]);
    host.check(100).await;
    assert_eq!(host.fired(&routine), [["b"]]);
    assert_eq!(host.view(&routine).failing, Some(false));
}

#[tokio::test]
async fn a_tool_that_stopped_being_read_only_is_not_called() {
    let host = host();
    host.inbox(&["a"]);
    let routine = host.save(draft("Answer it.", source()));
    host.check(0).await;
    host.app.lists("Mail", Ok(vec![mail_tool(false)]));
    host.check(1).await;
    assert_eq!(host.calls(), 1);
    assert_eq!(
        host.runs(&routine)[0].stop_reason.as_deref(),
        Some("app_tool_not_read_only: Mail")
    );
}

#[tokio::test]
async fn items_that_did_not_reach_the_member_come_again() {
    let host = host();
    host.inbox(&["a"]);
    let routine = host.save(draft("Answer it.", source()));
    host.check(0).await;
    let delivering = host.chats.reply.lock().clone();
    host.inbox(&["b", "a"]);
    *host.chats.reply.lock() = Some(Err(RoutinePostError::Busy));
    host.check(1).await;
    assert_eq!(host.runs(&routine)[0].status, RunStatus::Skipped);
    *host.chats.reply.lock() = delivering;
    host.check(2).await;
    host.check(3).await;
    assert_eq!(host.fired(&routine), [["b"]]);

    // A turn that started and then failed is not repeated.
    host.inbox(&["c", "b", "a"]);
    *host.chats.reply.lock() = Some(Err(RoutinePostError::Unavailable("turn_failed")));
    host.check(4).await;
    *host.chats.reply.lock() = Some(Ok(RoutineTurn {
        chat_id: "chat-ana".into(),
        summary: None,
    }));
    host.check(6).await;
    assert_eq!(host.fired(&routine), [["b"]]);
}

#[tokio::test]
async fn a_paused_member_is_not_checked_for_and_gets_the_items_later() {
    let host = host();
    host.inbox(&["a"]);
    let routine = host.save(draft("Answer it.", source()));
    host.check(0).await;
    let delivering = host.chats.reply.lock().clone();
    host.inbox(&["b", "a"]);
    *host.chats.reply.lock() = Some(Err(RoutinePostError::Paused));
    host.check(1).await;
    assert_eq!((host.runs(&routine).len(), host.calls()), (0, 1));
    *host.chats.reply.lock() = delivering;
    host.check(2).await;
    assert_eq!(host.fired(&routine), [["b"]]);
}

#[tokio::test]
async fn a_burst_is_split_and_an_hour_starts_only_so_many_runs() {
    let host = host();
    host.inbox(&[]);
    let routine = host.save(draft("Answer it.", source()));
    host.check(0).await;
    let many: Vec<String> = (0..45).map(|n| format!("m{n}")).collect();
    let many: Vec<&str> = many.iter().map(String::as_str).collect();
    host.inbox(&many);
    for n in 1..=4 {
        host.check(n).await;
    }
    let sizes: Vec<usize> = host.fired(&routine).iter().map(Vec::len).collect();
    assert_eq!(sizes, [20, 20, 5]);

    let mut calls = 0;
    for n in 5..=12 {
        host.inbox(&[&format!("late-{n}")]);
        host.check(n).await;
        if n == 7 {
            calls = host.calls();
        }
    }
    let started = u32::try_from(host.runs(&routine).len()).unwrap();
    assert_eq!(started, MAX_RUNS_PER_HOUR);
    assert_eq!(host.calls(), calls, "over the limit the app is left alone");
    host.check(14).await;
    assert_eq!(host.fired(&routine).last().unwrap(), &["late-12"]);
}

#[tokio::test]
async fn outside_its_hours_a_routine_only_takes_its_first_look() {
    let host = host();
    host.inbox(&["a"]);
    let mut from_nine = source();
    from_nine.active_hours = Some(ActiveHours {
        from: "09:00".into(),
        to: "17:00".into(),
        timezone: "UTC".into(),
    });
    let routine = host.save(draft("Answer it.", from_nine));
    host.check(0).await;
    host.inbox(&["b", "a"]);
    host.check(1).await;
    assert_eq!((host.calls(), host.runs(&routine).len()), (1, 0));
    host.check(12).await;
    assert_eq!(host.fired(&routine), [["b"]]);
}

#[tokio::test(start_paused = true)]
async fn hours_that_end_while_the_app_answers_leave_the_items_new() {
    const DAY: i64 = 24 * 60 * 60 * 1000;
    let host = host();
    host.inbox(&["a"]);
    let mut from_nine = source();
    from_nine.active_hours = Some(ActiveHours {
        from: "09:00".into(),
        to: "17:00".into(),
        timezone: "UTC".into(),
    });
    let routine = host.save(draft("Answer it.", from_nine));
    host.check(0).await;
    host.inbox(&["b", "a"]);
    host.while_asked(12).await;
    host.te.clock.set(T0 + DAY);
    host.until(|| host.te.engine.tasks.is_empty()).await;
    assert!(host.runs(&routine).is_empty());
    host.check(DAY / EVERY + 12).await;
    assert_eq!(host.fired(&routine), [["b"]]);
}

#[tokio::test]
async fn missed_checks_follow_the_routines_choice() {
    for (missed, expected) in [(Missed::RunOnce, 1), (Missed::Skip, 0)] {
        let host = host();
        host.inbox(&["a"]);
        let routine = host.save(RoutineDraft {
            missed,
            ..draft("Answer it.", source())
        });
        host.check(0).await;
        host.inbox(&["b", "a"]);
        host.check(50).await;
        host.check(51).await;
        assert_eq!(host.fired(&routine).len(), expected);
        let runs = host.runs(&routine);
        assert_eq!(runs.len(), 1);
        if missed == Missed::Skip {
            assert_eq!(runs[0].status, RunStatus::Skipped);
            assert_eq!(runs[0].stop_reason.as_deref(), Some(MISSED_REASON));
            let event = runs[0].event.as_ref().unwrap();
            assert_eq!((event.count, event.items.len()), (1, 0));
        }
    }
}

#[tokio::test]
async fn an_old_item_that_moves_onto_the_list_is_not_new() {
    let host = host();
    let mut timed = source();
    timed.time = Some(serde_json::from_value(json!("{{item.at}}")).unwrap());
    host.inbox_of(vec![json!({ "id": "a", "at": T0 })]);
    let routine = host.save(draft("Answer it.", timed));
    host.check(0).await;
    host.inbox_of(vec![
        json!({ "id": "last-week", "at": T0 - 7 * 86_400_000 }),
        json!({ "id": "now", "at": T0 + EVERY }),
    ]);
    host.check(1).await;
    assert_eq!(host.fired(&routine), [["now"]]);
}

#[tokio::test]
async fn an_app_is_asked_before_a_person_can_turn_the_routine_on() {
    let host = host();
    let code = |source: AppItems| {
        let service = &host.service;
        async move {
            match service.check_app(&ana(), &source).await {
                Ok(()) => None,
                Err(ServiceError::HasIssues(issues)) => Some(issues[0].code),
                Err(error) => panic!("{error}"),
            }
        }
    };
    assert_eq!(code(source()).await, None);
    let mut elsewhere = source();
    elsewhere.server_id = "srv-other".into();
    assert_eq!(code(elsewhere).await, Some(IssueCode::UnknownMcpServer));
    let mut unknown = source();
    unknown.tool = "read_mail".into();
    assert_eq!(code(unknown).await, Some(IssueCode::UnknownMcpTool));

    let strict = ToolSchema {
        read_only: true,
        ..tool(
            "search_mail",
            json!({ "type": "object", "required": ["query"] }),
            None,
        )
    };
    host.app.lists("Mail", Ok(vec![strict]));
    assert_eq!(code(source()).await, Some(IssueCode::InvalidMcpArguments));
    host.app.lists("Mail", Ok(vec![mail_tool(false)]));
    assert_eq!(code(source()).await, Some(IssueCode::McpToolNotReadOnly));
    host.app.lists("Mail", Err(McpFailure::AuthRequired));
    assert_eq!(code(source()).await, Some(IssueCode::McpServerUnavailable));
    assert_eq!(host.calls(), 0, "asking lists the tools and calls none");
    assert!(host.app.list_calls.load(Ordering::SeqCst) > 0);

    let mut named = source();
    named.server_id = " mail".into();
    host.service.name_to_app(&ana(), &mut named);
    assert_eq!(named.server_id, "srv-mail");
}

#[tokio::test]
async fn an_id_the_last_list_used_too_is_new_on_another_list() {
    for off_meanwhile in [false, true] {
        let host = host();
        host.inbox(&["1", "2", "3"]);
        let routine = host.save(draft("Answer it.", source()));
        host.check(0).await;

        host.inbox(&["1"]);
        if off_meanwhile {
            host.service.enable_routine(&routine.id, false).unwrap();
        }
        let edited = host.edit(&routine, draft("Answer it.", vip()));
        if off_meanwhile {
            host.service.enable_routine(&routine.id, true).unwrap();
        }
        host.check(1).await;
        assert!(host.runs(&routine).is_empty(), "off: {off_meanwhile}");
        host.inbox(&["2", "1"]);
        host.check(2).await;
        assert_eq!(host.fired(&routine), [["2"]], "off: {off_meanwhile}");

        // Back on the first list, only what was never seen there is new.
        host.inbox(&["1", "2", "3"]);
        host.edit(&edited, draft("Answer it.", source()));
        host.check(3).await;
        host.inbox(&["1", "2", "3", "4"]);
        host.check(4).await;
        assert_eq!(host.fired(&routine), [["2"], ["4"]], "off: {off_meanwhile}");
    }
}

#[tokio::test]
async fn an_item_is_forgotten_90_days_after_it_was_last_listed() {
    let host = host();
    host.inbox(&["gone", "listed"]);
    let routine = host.save(draft("Answer it.", source()));
    host.check(0).await;
    host.inbox(&["listed"]);
    for day in [30, 60, 91] {
        host.check(day * DAY).await;
        assert_eq!(host.te.store.event_items_seen(&routine.id), 2);
    }
    let now = host.te.engine.now_ms();
    host.te.store.prune_events(now).unwrap();
    assert_eq!(host.te.store.event_items_seen(&routine.id), 1);
    host.inbox(&["gone", "listed"]);
    host.check(92 * DAY).await;
    assert_eq!(host.fired(&routine), [["gone"]]);

    // A host that was off for longer still knows them.
    host.check(300 * DAY).await;
    assert_eq!(host.te.store.event_items_seen(&routine.id), 2);
    assert_eq!(host.chats.posts.lock().len(), 1);
}

#[tokio::test]
async fn items_of_a_list_no_longer_watched_are_forgotten_too() {
    let host = host();
    host.inbox(&["1", "2", "3"]);
    let routine = host.save(draft("Answer it.", source()));
    host.check(0).await;
    host.inbox(&["1"]);
    let edited = host.edit(&routine, draft("Answer it.", vip()));
    host.check(1).await;
    assert_eq!(host.te.store.event_items_seen(&routine.id), 4);
    host.check(91 * DAY).await;
    let now = host.te.engine.now_ms();
    host.te.store.prune_events(now).unwrap();
    assert_eq!(host.te.store.event_items_seen(&routine.id), 1);

    // On a schedule it watches nothing, however long it stays on.
    host.edit(&edited, hourly("New mail", "Answer it."));
    host.te.store.prune_events(now + 91 * DAY * EVERY).unwrap();
    assert_eq!(host.te.store.event_items_seen(&routine.id), 0);
}

#[tokio::test(start_paused = true)]
async fn a_run_in_progress_holds_the_items_back() {
    let host = host();
    host.inbox(&["a"]);
    let routine = host.save(draft("Answer it.", source()));
    host.check(0).await;
    let delivering = host.chats.reply.lock().take();
    host.inbox(&["b", "a"]);

    let by_hand = host.service.run_routine_now(&routine.id, None).unwrap();
    host.tick(1);
    host.until(|| host.te.engine.tasks.len() == 1).await;
    assert_eq!(host.calls(), 1, "the app is not asked during a run");
    assert!(host.service.cancel_routine_run(&by_hand.run_id).unwrap());
    host.until(|| host.te.engine.tasks.is_empty()).await;

    // One that starts while the app answers leaves the items new too.
    host.while_asked(2).await;
    let by_hand = host.service.run_routine_now(&routine.id, None).unwrap();
    host.until(|| host.te.engine.tasks.len() == 1).await;
    assert_eq!(host.runs(&routine).len(), 2, "no run beside the other");
    assert!(host.service.cancel_routine_run(&by_hand.run_id).unwrap());
    host.until(|| host.te.engine.tasks.is_empty()).await;

    *host.chats.reply.lock() = delivering;
    host.check(3).await;
    host.check(4).await;
    assert_eq!(host.fired(&routine), [["b"]]);
}

#[tokio::test(start_paused = true)]
async fn a_routine_that_changed_while_its_app_answered_uses_nothing() {
    let host = host();
    host.inbox(&["a"]);
    let routine = host.save(draft("Answer it.", source()));
    host.check(0).await;
    host.inbox(&["b", "a"]);
    host.while_asked(1).await;
    host.edit(&routine, draft("Answer it kindly.", source()));
    host.until(|| host.te.engine.tasks.is_empty()).await;
    assert!(host.runs(&routine).is_empty());
    host.check(2).await;
    assert_eq!(host.fired(&routine), [["b"]]);

    host.inbox(&["c", "b", "a"]);
    host.while_asked(3).await;
    host.service.enable_routine(&routine.id, false).unwrap();
    host.until(|| host.te.engine.tasks.is_empty()).await;
    assert_eq!(host.runs(&routine).len(), 1);
    assert_eq!(host.te.store.event_items_seen(&routine.id), 2);
}

#[tokio::test]
async fn a_run_the_host_died_on_before_its_turn_gives_the_items_back() {
    let first = host();
    first.inbox(&["a"]);
    let routine = first.save(draft("Answer it.", source()));
    first.check(0).await;

    // The write of a check, and then nothing more from this host.
    let store = first.te.store.clone();
    let live = first.service.routine(&routine.id).unwrap();
    let list = json!({ "messages": [{ "id": "b" }, { "id": "a" }] });
    let found = read_found(&source(), &list).unwrap();
    let generation = store.event_state(&routine.id).unwrap().generation;
    let at = T0 + EVERY;
    let run = new_run(&live, RunTrigger::Event, at, at);
    let outcome = store.commit_poll(&live, generation, &found, run, at);
    assert!(matches!(outcome.unwrap(), PollOutcome::Fired(_)));

    let host = host_on(store);
    host.inbox(&["b", "a"]);
    host.te.clock.set(T0 + 2 * EVERY);
    host.te.engine.boot();
    host.check(2).await;
    host.check(3).await;
    let statuses: Vec<RunStatus> = host.runs(&routine).iter().map(|run| run.status).collect();
    assert_eq!(statuses, [RunStatus::Failed, RunStatus::Succeeded]);
    assert_eq!(host.fired(&routine), [["b"]]);
}

#[tokio::test]
async fn a_write_that_fails_half_way_leaves_no_run_and_the_item_new() {
    let host = host();
    host.inbox(&["a"]);
    let routine = host.save(draft("Answer it.", source()));
    host.check(0).await;
    host.inbox(&["b", "a"]);
    host.te.store.fail_event_items(true);
    host.check(1).await;
    assert_eq!(host.calls(), 2);
    assert!(host.runs(&routine).is_empty());
    host.te.store.fail_event_items(false);
    host.check(2).await;
    assert_eq!(host.fired(&routine), [["b"]]);
}

#[tokio::test]
async fn with_times_the_oldest_items_go_first() {
    let host = host();
    let mut timed = source();
    timed.time = Some(serde_json::from_value(json!("{{item.at}}")).unwrap());
    host.inbox(&[]);
    let routine = host.save(draft("Answer it.", timed));
    host.check(0).await;
    let newest_first = (0..25).rev();
    host.inbox_of(
        newest_first
            .map(|n| json!({ "id": format!("m{n}"), "at": T0 + n }))
            .collect(),
    );
    host.check(1).await;
    host.check(2).await;
    let fired = host.fired(&routine);
    assert_eq!(fired.iter().map(Vec::len).collect::<Vec<_>>(), [20, 5]);
    assert_eq!((fired[0][0].as_str(), fired[1][4].as_str()), ("m0", "m24"));
}

#[tokio::test]
async fn an_item_without_a_time_goes_after_the_ones_that_have_one() {
    let host = host();
    let mut timed = source();
    timed.time = Some(serde_json::from_value(json!("{{item.at}}")).unwrap());
    host.inbox(&[]);
    let routine = host.save(draft("Answer it.", timed));
    host.check(0).await;
    host.inbox_of(vec![
        json!({ "id": "x" }),
        json!({ "id": "late", "at": T0 + 2 }),
        json!({ "id": "y" }),
        json!({ "id": "early", "at": T0 + 1 }),
    ]);
    host.check(1).await;
    assert_eq!(host.fired(&routine), [["early", "late", "x", "y"]]);
}
