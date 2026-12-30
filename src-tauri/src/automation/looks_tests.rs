//! The rules and rows behind looks and ideas, without an agent.

use std::sync::Arc;

use serde_json::json;

use super::engine::MemberChats;
use super::events::{AppItems, EventTrigger};
use super::initiative::{
    holding, Answer, Day, Draft, Facts, Hire, HoldReason, Holding, Hours, Idea, IdeaState, Level,
    Settings, SettingsChange, StartOutcome, IDEA_LIFETIME_MS, MAX_LOOKS_PER_MEMBER,
    REPEAT_WINDOW_MS, RESTORE_WINDOW_MS,
};
use super::mcp::test_support::{registry, server, tool, FakeMcp};
use super::mcp::ToolSchema;
use super::model::{Automation, AutomationId, IssueCode, Purpose, RunId, RunStatus, Trigger};
use super::routines::{RoutineRef, MAX_ROUTINES_PER_OWNER};
use super::scope::Owner;
use super::service::{AutomationService, ServiceError};
use super::store::{AutomationStore, IdeaRefusal, StoredInitiative, MIGRATIONS};
use super::test_support::{
    any_time, hourly, look_run, no_history, ops, suggesting, test_engine_with_apps, FakeChats,
    TestEngine,
};
use crate::crew::model::MemberId;

/// 2027-01-15 08:00 UTC, a Friday.
pub(super) const T0: i64 = 1_800_000_000_000;
pub(super) const MINUTE: i64 = 60_000;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;

fn member() -> MemberId {
    MemberId::parse("ana").unwrap()
}

/// `ana` as she was hired at `at`.
fn hired(at: i64) -> Hire {
    Hire {
        member: member(),
        at,
    }
}

pub(super) fn ana() -> Hire {
    hired(T0)
}

pub(super) struct Host {
    pub(super) te: TestEngine,
    pub(super) service: AutomationService,
}

fn host() -> Host {
    host_with(AutomationStore::open_in_memory().unwrap())
}

pub(super) fn host_with(store: AutomationStore) -> Host {
    let app = FakeMcp::new();
    let schema = json!({ "type": "object", "properties": { "in": { "type": "string" } } });
    let reads = |name: &str, read_only: bool| ToolSchema {
        read_only,
        ..tool(name, schema.clone(), None)
    };
    app.lists(
        "Mail",
        Ok(vec![reads("search_mail", true), reads("send_mail", false)]),
    );
    let chats: Arc<dyn MemberChats> = FakeChats::delivering();
    let te = test_engine_with_apps(
        Arc::new(store),
        chats,
        registry(vec![server("srv-mail", "Mail")]),
        app,
    );
    te.clock.set(T0);
    let service = AutomationService::new(te.engine.clone(), no_history());
    Host { te, service }
}

pub(super) fn source() -> AppItems {
    serde_json::from_value(json!({
        "server_id": "srv-mail", "tool": "search_mail",
        "items": "{{result.messages}}", "key": "{{item.id}}", "every_ms": 1_800_000
    }))
    .unwrap()
}

/// Another list of the same app.
pub(super) fn vip() -> AppItems {
    AppItems {
        arguments: serde_json::from_value(json!([{ "name": "in", "value": "vip" }])).unwrap(),
        ..source()
    }
}

pub(super) fn draft(title: &str, topic: &str) -> Draft {
    Draft {
        title: title.to_string(),
        text: format!("Do {title}"),
        why: "It is new".to_string(),
        topic: topic.to_string(),
        rules: Vec::new(),
    }
}

pub(super) fn change(look: &Automation) -> Option<RoutineRef> {
    Some(RoutineRef {
        id: look.id.clone(),
        base_revision: look.revision,
    })
}

impl Host {
    pub(super) fn store(&self) -> &AutomationStore {
        &self.te.store
    }

    pub(super) async fn look(&self, hire: &Hire) -> Automation {
        self.service
            .save_look(hire, None, None, source())
            .await
            .unwrap()
    }

    /// A look of a member that may suggest.
    pub(super) async fn looking(&self, hire: &Hire) -> Automation {
        self.service.set_initiative(hire, 0, suggesting()).unwrap();
        self.look(hire).await
    }

    pub(super) fn run_of(&self, look: &Automation) -> RunId {
        let now = self.te.engine.now_ms();
        let run = look_run(look, now);
        self.store().insert_run(&run).unwrap();
        run.id
    }

    /// Ends a run of `look` with `drafts`; answers the titles it kept.
    pub(super) fn think(&self, hire: &Hire, look: &Automation, drafts: Vec<Draft>) -> Vec<String> {
        let run = self.run_of(look);
        let now = self.te.engine.now_ms();
        let before = self.ideas(hire).len();
        let kept = self
            .store()
            .finish_look(hire, &look.id, &run, drafts, now)
            .unwrap();
        let mut ideas = self.ideas(hire);
        assert_eq!(ideas.len(), before + kept.len());
        // Oldest first.
        ideas.reverse();
        ideas
            .into_iter()
            .filter(|idea| idea.created_at == now)
            .map(|idea| idea.body.title)
            .collect()
    }

    /// One waiting idea with the topic `mail`.
    pub(super) async fn idea(&self) -> Idea {
        let look = self.looking(&ana()).await;
        self.think(&ana(), &look, vec![draft("Answer Sam", "mail")]);
        self.ideas(&ana()).remove(0)
    }

    pub(super) fn ideas(&self, hire: &Hire) -> Vec<Idea> {
        self.store().ideas(hire, 0, 100).unwrap()
    }

    fn state(&self, id: &str) -> IdeaState {
        self.store().idea(id).unwrap().unwrap().state
    }
}

pub(super) fn closed(refused: Result<Idea, IdeaRefusal>) -> IdeaState {
    match refused {
        Err(IdeaRefusal::Closed(state)) => state,
        other => panic!("expected a closed idea, got {other:?}"),
    }
}

#[test]
fn an_older_database_reads_as_routines_and_members_that_are_quiet() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("automations.sqlite");
    {
        let db = rusqlite::Connection::open(&path).unwrap();
        for sql in &MIGRATIONS[..7] {
            db.execute_batch(sql).unwrap();
        }
        db.pragma_update(None, "user_version", 7).unwrap();
        db.execute_batch(
            r#"INSERT INTO automation (id, project_id, name, revision, approved_revision, enabled,
                   trigger_json, graph_json, isolation, next_run_at, created_at, updated_at)
               VALUES ('old', 'crew:ana', 'Old', 1, 1, 1,
                   '{"kind":"schedule","schedule":{"kind":"every","every_ms":60000,"anchor_ms":0}}',
                   '{"nodes":[],"edges":[]}', 'shared_in_root', 60000, 1, 1);"#,
        )
        .unwrap();
    }
    let store = AutomationStore::open(&path).unwrap();
    let old = store
        .get(&AutomationId::from("old".to_string()))
        .unwrap()
        .unwrap();
    assert_eq!(old.purpose, Purpose::Routine);
    assert!(serde_json::to_value(&old).unwrap().get("purpose").is_none());
    assert_eq!(
        store.initiative(&hired(1)).unwrap(),
        StoredInitiative::default()
    );
    assert_eq!(StoredInitiative::default().settings.level, Level::Quiet);
    assert!(store.looks(&hired(1)).unwrap().is_empty());
    assert!(store.initiative_members().unwrap().is_empty());
}

#[tokio::test]
async fn a_look_keeps_only_the_ideas_that_pass_the_rules() {
    let host = host();
    let look = host.looking(&ana()).await;
    let long = |n: usize| "x".repeat(n);
    let first = host.think(
        &ana(),
        &look,
        vec![
            draft(&long(81), "mail"),
            Draft {
                text: long(241),
                ..draft("Long text", "mail")
            },
            Draft {
                why: long(161),
                ..draft("Long reason", "mail")
            },
            draft("Long topic", &long(41)),
            draft(" \u{202e} ", "mail"),
            draft("No topic", "\n"),
            Draft {
                text: "Answer\nSam\u{7} now".to_string(),
                ..draft("  Answer\tSam ", " Mail ")
            },
        ],
    );
    assert_eq!(first, ["Answer Sam"]);
    let kept = host.ideas(&ana()).remove(0);
    assert_eq!(
        (kept.body.text.as_str(), kept.topic.as_str()),
        ("Answer Sam now", "mail")
    );
    assert_eq!(kept.body.source, "Mail · search_mail");
    assert_eq!(kept.expires_at, T0 + IDEA_LIFETIME_MS);

    // The same title again, a muted topic, and the most one look may leave.
    host.service.answer_idea(&kept.id, Answer::Mute).unwrap();
    host.te.clock.set(T0 + HOUR);
    let second = host.think(
        &ana(),
        &look,
        vec![
            draft("ANSWER  sam", "other"),
            draft("Muted", "MAIL"),
            draft("one", "a"),
            draft("two", "a"),
            draft("three", "a"),
            draft("four", "a"),
        ],
    );
    assert_eq!(second, ["one", "two", "three"]);
    // Two more fill the five that may wait.
    host.te.clock.set(T0 + 2 * HOUR);
    let third = host.think(
        &ana(),
        &look,
        vec![draft("four", "a"), draft("five", "a"), draft("six", "a")],
    );
    assert_eq!(third, ["four", "five"]);

    host.te.clock.set(T0 + REPEAT_WINDOW_MS);
    let later = host.think(&ana(), &look, vec![draft("Answer Sam", "other")]);
    assert_eq!(later, ["Answer Sam"], "after 30 days it may come back");
}

#[tokio::test]
async fn nothing_is_kept_for_a_look_that_is_gone_or_a_member_that_went_quiet() {
    let host = host();
    let look = host.looking(&ana()).await;
    let run = host.run_of(&look);
    let quiet = SettingsChange {
        level: Some(Level::Quiet),
        ..SettingsChange::default()
    };
    host.service.set_initiative(&ana(), 1, quiet).unwrap();
    let finish = |look: &Automation, run: &RunId| {
        host.store()
            .finish_look(&ana(), &look.id, run, vec![draft("one", "a")], T0)
            .unwrap()
            .len()
    };
    assert_eq!(finish(&look, &run), 0);
    let ended = host.store().get_run(&run).unwrap().unwrap();
    assert_eq!(ended.status, RunStatus::Cancelled);

    host.service
        .set_initiative(&ana(), 2, suggesting())
        .unwrap();
    let run = host.run_of(&look);
    host.service.delete_look(&look.id, look.revision).unwrap();
    assert_eq!(finish(&look, &run), 0);
    assert!(host.ideas(&ana()).is_empty());
}

#[tokio::test]
async fn an_answer_holds_and_can_be_taken_back_for_ten_minutes() {
    let host = host();
    let idea = host.idea().await;
    let answer = |answer| host.service.answer_idea(&idea.id, answer);
    let muted = || host.store().muted_topics(&ana()).unwrap();

    let dismissed = answer(Answer::Dismiss).unwrap();
    assert_eq!(
        (dismissed.state, dismissed.answered_at),
        (IdeaState::Dismissed, Some(T0))
    );
    assert_eq!(answer(Answer::Dismiss).unwrap(), dismissed, "asked twice");
    assert_eq!(closed(answer(Answer::Mute)), IdeaState::Dismissed);
    let back = answer(Answer::Restore).unwrap();
    assert_eq!((back.state, back.answered_at), (IdeaState::New, None));

    answer(Answer::Mute).unwrap();
    assert_eq!(muted(), ["mail"]);
    host.te.clock.set(T0 + RESTORE_WINDOW_MS);
    answer(Answer::Restore).unwrap();
    assert!(muted().is_empty(), "muting it is undone with it");

    answer(Answer::Mute).unwrap();
    host.te.clock.set(T0 + 2 * RESTORE_WINDOW_MS + 1);
    assert_eq!(closed(answer(Answer::Restore)), IdeaState::Muted);
    host.service.unmute_topic(&ana(), " MAIL ").unwrap();
    host.service.unmute_topic(&ana(), "mail").unwrap();
    assert!(muted().is_empty());
    assert!(matches!(
        host.service.answer_idea("nobody", Answer::Dismiss),
        Err(IdeaRefusal::NotFound)
    ));
}

#[tokio::test]
async fn an_idea_nobody_answers_expires_on_the_tick() {
    let host = host();
    let idea = host.idea().await;
    let mut changes = host.service.subscribe();
    host.te.clock.set(idea.expires_at);
    // Between the time and the tick it is already too old to start.
    assert_eq!(
        closed(host.service.claim_idea(&idea.id, None)),
        IdeaState::Expired
    );
    host.te.engine.tick();
    assert_eq!(host.state(&idea.id), IdeaState::Expired);
    let mut told = Vec::new();
    while let Ok(change) = changes.try_recv() {
        told.push(change.project_id);
    }
    assert!(told.contains(&"crew:ana".to_string()));
}

#[tokio::test]
async fn only_one_start_gets_an_idea() {
    let host = host();
    let idea = host.idea().await;
    let edited = Some("Answer Sam in Dutch".to_string());
    let claimed = host.service.claim_idea(&idea.id, edited).unwrap();
    assert_eq!(claimed.state, IdeaState::Starting);
    assert!(claimed.body.edited);
    assert_eq!(claimed.body.text, "Answer Sam in Dutch");
    assert_eq!(
        closed(host.service.claim_idea(&idea.id, None)),
        IdeaState::Starting
    );
    assert_eq!(
        closed(host.service.answer_idea(&idea.id, Answer::Dismiss)),
        IdeaState::Starting
    );

    // The host stopped before it could note the chat.
    let starting = host.store().starting_ideas().unwrap();
    assert_eq!(starting.len(), 1);
    host.service
        .end_start(&idea.id, StartOutcome::NotSent)
        .unwrap();
    assert_eq!(host.state(&idea.id), IdeaState::New);
    host.service.claim_idea(&idea.id, None).unwrap();
    let started = host
        .service
        .end_start(&idea.id, StartOutcome::Sent("chat-ana".to_string()))
        .unwrap();
    assert_eq!(started.state, IdeaState::Started);
    assert_eq!(started.body.chat_id.as_deref(), Some("chat-ana"));
    assert!(host.store().starting_ideas().unwrap().is_empty());
    for answer in [Answer::Dismiss, Answer::Mute, Answer::Restore] {
        assert_eq!(
            closed(host.service.answer_idea(&idea.id, answer)),
            IdeaState::Started
        );
    }
}

#[tokio::test]
async fn settings_are_checked_and_move_the_looks() {
    let host = host();
    let look = host.looking(&ana()).await;
    let set = |revision, change| host.service.set_initiative(&ana(), revision, change);
    let every = |every_ms| SettingsChange {
        every_ms: Some(every_ms),
        ..SettingsChange::default()
    };
    assert!(matches!(
        set(0, every(900_000)),
        Err(ServiceError::RevisionConflict { current: 1 })
    ));
    for every_ms in [899_999, 86_400_001] {
        let Err(ServiceError::HasIssues(issues)) = set(1, every(every_ms)) else {
            panic!("{every_ms} was taken");
        };
        assert_eq!(issues[0].code, IssueCode::EventCadenceOutOfRange);
    }
    let hours = |change: fn(&mut Hours)| {
        let mut hours = any_time();
        change(&mut hours);
        SettingsChange {
            hours: Some(hours),
            ..SettingsChange::default()
        }
    };
    for bad in [
        hours(|h| h.days.clear()),
        hours(|h| h.from = "8:00".to_string()),
        hours(|h| h.to = "24:00".to_string()),
        hours(|h| h.to = h.from.clone()),
        hours(|h| h.timezone = "Mars/Base".to_string()),
    ] {
        let Err(ServiceError::HasIssues(issues)) = set(1, bad.clone()) else {
            panic!("{bad:?} was taken");
        };
        assert_eq!(issues[0].code, IssueCode::InvalidActiveHours);
    }
    for bad in [
        SettingsChange {
            stop_at_percent: Some(9),
            ..SettingsChange::default()
        },
        SettingsChange {
            max_looks_per_day: Some(49),
            ..SettingsChange::default()
        },
        SettingsChange {
            max_acts_per_day: Some(0),
            ..SettingsChange::default()
        },
        SettingsChange {
            model: Some(Some("two\nlines".to_string())),
            ..SettingsChange::default()
        },
    ] {
        assert!(matches!(set(1, bad), Err(ServiceError::InvalidInput(_))));
    }

    set(1, every(900_000)).unwrap();
    let every_of = |look: &AutomationId| {
        let Trigger::Event {
            event: EventTrigger::AppItems(source),
        } = host.store().get(look).unwrap().unwrap().trigger
        else {
            panic!("a look watches an app");
        };
        source.every_ms
    };
    assert_eq!(every_of(&look.id), 900_000);
    let other = host.look(&ana()).await;
    assert_eq!(every_of(&other.id), 900_000, "a new look gets it too");
    let view = host.service.member_initiative(&ana(), None).unwrap();
    assert_eq!((view.revision, view.every_ms), (2, 900_000));
    assert_eq!(view.level, Level::Suggest, "what was not sent stays");
    let source = &view.looks[0].source;
    assert_eq!(source["kind"], "app_items");
    assert!(source.get("every_ms").is_none() && source.get("active_hours").is_none());
}

#[tokio::test]
async fn a_look_is_saved_changed_and_deleted() {
    let host = host();
    let look = host.look(&ana()).await;
    assert_eq!((look.revision, look.enabled), (1, true));
    assert_eq!(look.name, "Mail · search_mail");

    let edit = |look: &Automation, enabled: Option<bool>, source: AppItems| {
        let (service, change) = (&host.service, change(look));
        async move { service.save_look(&ana(), change, enabled, source).await }
    };
    let off = edit(&look, Some(false), vip()).await.unwrap();
    assert_eq!((off.revision, off.enabled), (2, false));
    assert!(matches!(
        edit(&look, None, source()).await,
        Err(ServiceError::RevisionConflict { current: 2 })
    ));
    for (tool, code) in [
        ("send_mail", IssueCode::McpToolNotReadOnly),
        ("no_such", IssueCode::UnknownMcpTool),
    ] {
        let source = AppItems {
            tool: tool.to_string(),
            ..source()
        };
        let Err(ServiceError::HasIssues(issues)) = edit(&off, Some(true), source).await else {
            panic!("{tool} was taken");
        };
        assert_eq!(issues[0].code, code);
    }
    let other = hired(T0 - 1);
    assert!(
        matches!(
            host.service
                .save_look(&hired(T0 + 1), change(&off), None, source())
                .await,
            Err(ServiceError::NotFound(_))
        ),
        "a later hire has no such look"
    );
    assert_eq!(host.store().looks(&other).unwrap().len(), 1);

    assert!(matches!(
        host.service.delete_look(&off.id, 1),
        Err(ServiceError::RevisionConflict { current: 2 })
    ));
    host.service.delete_look(&off.id, 2).unwrap();
    host.service.delete_look(&off.id, 2).unwrap();
    assert!(matches!(
        host.service
            .delete_look(&AutomationId::from("nothing".to_string()), 1),
        Err(ServiceError::NotFound(_))
    ));

    for _ in 0..MAX_LOOKS_PER_MEMBER {
        host.look(&ana()).await;
    }
    assert!(matches!(
        host.service.save_look(&ana(), None, None, source()).await,
        Err(ServiceError::InvalidInput(_))
    ));
}

#[tokio::test]
async fn routines_show_no_look_and_reach_none() {
    let host = host();
    let look = host.look(&ana()).await;
    let run = host.run_of(&look);
    let mut routines = Vec::new();
    for n in 0..MAX_ROUTINES_PER_OWNER {
        let draft = hourly(&format!("Digest {n}"), "Sum up.");
        routines.push(
            host.service
                .save_routine(&member(), None, draft, Some(true))
                .unwrap(),
        );
    }
    assert!(matches!(
        host.service
            .save_routine(&member(), None, hourly("One more", "Hi"), None),
        Err(ServiceError::InvalidInput(_))
    ));
    assert_eq!(host.service.routines().unwrap().len(), routines.len());

    // The look's run is the newest, and takes no place on the page.
    let digest = host.run_of(&routines[0]);
    host.te.clock.set(T0 + 1);
    host.run_of(&look);
    let page = host
        .service
        .routine_runs(Some(&Owner::from(&member())), None, None, 1)
        .unwrap();
    assert_eq!(page.len(), 1);
    assert_eq!(page[0].run_id, digest);
    assert!(host
        .service
        .routine_runs(None, Some(&look.id), None, 10)
        .unwrap()
        .is_empty());

    let not_found = |result: Result<(), ServiceError>| {
        assert!(
            matches!(result, Err(ServiceError::NotFound(_))),
            "{result:?}"
        );
    };
    let (service, id) = (&host.service, &look.id);
    not_found(service.routine(id).map(|_| ()));
    not_found(service.enable_routine(id, false).map(|_| ()));
    not_found(service.approve_routine(id, 1, true).map(|_| ()));
    not_found(service.run_routine_now(id, None).map(|_| ()));
    not_found(service.cancel_routine_run(&run).map(|_| ()));
    not_found(service.delete_routine(id, None));
    not_found(service.delete_look(&routines[0].id, 1));
    not_found(service.get(id).map(|_| ()));
    assert_eq!(host.store().looks(&ana()).unwrap().len(), 1);
}

#[tokio::test]
async fn letting_go_removes_everything_and_a_new_hire_starts_quiet() {
    let host = host();
    let idea = host.idea().await;
    host.service.answer_idea(&idea.id, Answer::Mute).unwrap();
    let again = hired(T0 + HOUR);
    host.te.clock.set(T0 + HOUR);
    host.service
        .set_initiative(&again, 0, suggesting())
        .unwrap();
    let kept = host.look(&again).await;

    host.service
        .delete_member_routines(&member(), u64::try_from(T0 + HOUR).unwrap())
        .unwrap();
    assert!(host.store().idea(&idea.id).unwrap().is_none());
    assert!(host.store().muted_topics(&ana()).unwrap().is_empty());
    assert_eq!(
        host.store().initiative(&ana()).unwrap(),
        StoredInitiative::default()
    );
    let looks = host.store().looks(&ana()).unwrap();
    assert_eq!(
        looks.iter().map(|look| &look.id).collect::<Vec<_>>(),
        [&kept.id]
    );
    assert_eq!(host.store().initiative(&again).unwrap().revision, 1);

    let third = hired(T0 + 2 * HOUR);
    let view = host.service.member_initiative(&third, None).unwrap();
    assert_eq!((view.revision, view.level), (0, Level::Quiet));
    assert!(view.looks.is_empty() && view.muted_topics.is_empty());
}

#[test]
fn a_look_node_is_only_in_a_look() {
    let spec = json!({ "kind": "look" });
    let graph = json!({
        "nodes": [{ "id": "look", "label": "Look", "spec": spec }],
        "edges": [{ "from": "trigger", "port": "out", "to": "look" }]
    });
    for project in ["p1", "crew:ana"] {
        let mut automation = Automation::new(project.into(), "test".into(), T0);
        automation.graph = serde_json::from_value(graph.clone()).unwrap();
        let issues = super::graph::validate(&automation);
        assert!(
            issues
                .iter()
                .any(|issue| issue.code == IssueCode::NodeNotAllowedInRoutine),
            "{project}"
        );
    }
    let host = host();
    let project = host.service.create("p1", "Digest").unwrap();
    let add = ops(json!([{ "op": "add_node", "node": {
        "id": "look", "label": "Look", "spec": spec } }]));
    assert!(matches!(
        host.service.apply_ops(&project.id, 1, &add),
        Err(ServiceError::InvalidInput(_))
    ));
}

/// What nothing holds back.
fn free(now_ms: i64) -> Facts {
    Facts {
        now_ms,
        looks_on: true,
        ..Facts::default()
    }
}

fn at_hours(days: Vec<Day>, from: &str, to: &str, timezone: &str) -> Settings {
    Settings {
        level: Level::Suggest,
        hours: Hours {
            days,
            from: from.to_string(),
            to: to.to_string(),
            timezone: timezone.to_string(),
        },
        ..Settings::default()
    }
}

#[test]
fn the_hours_may_pass_midnight_and_follow_their_zone() {
    let outside = |until| {
        Some(Holding {
            reason: HoldReason::OutsideHours,
            until: Some(until),
        })
    };
    // Friday 08:00 UTC is 15:00 in Jakarta.
    let jakarta = at_hours(vec![Day::Fri], "08:00", "15:00", "Asia/Jakarta");
    assert_eq!(holding(&jakarta, &free(T0 - 1)), None);
    let next_friday = T0 + 7 * DAY - 7 * HOUR;
    assert_eq!(holding(&jakarta, &free(T0)), outside(next_friday));

    // Friday 22:00 until Saturday 06:00.
    let night = at_hours(vec![Day::Fri], "22:00", "06:00", "UTC");
    assert_eq!(holding(&night, &free(T0)), outside(T0 + 14 * HOUR));
    assert_eq!(holding(&night, &free(T0 + 14 * HOUR)), None);
    assert_eq!(holding(&night, &free(T0 + 22 * HOUR - 1)), None);
    assert_eq!(
        holding(&night, &free(T0 + 22 * HOUR)),
        outside(T0 + 7 * DAY + 14 * HOUR)
    );

    // 2027-03-28 02:00 to 03:00 does not exist in Berlin.
    let gap = at_hours(vec![Day::Sun], "02:30", "05:00", "Europe/Berlin");
    let sunday = 1_806_192_000_000; // 2027-03-28 00:00 UTC
    assert_eq!(holding(&gap, &free(sunday)), outside(sunday + HOUR));
}

#[test]
fn the_first_reason_that_holds_is_shown() {
    let settings = Settings {
        hours: any_time(),
        level: Level::Suggest,
        ..Settings::default()
    };
    let midnight = Some(T0 + 16 * HOUR);
    let mut facts = Facts {
        now_ms: T0,
        looks_on: false,
        agent_unsupported: true,
        paused: true,
        paused_until: Some(T0 + 1),
        looks_today: 12,
        open_ideas: 5,
        failures: 3,
        failed_on: Some(T0),
        plan_used: Some(80.0),
    };
    let mut reasons = Vec::new();
    let steps: [fn(&mut Facts); 7] = [
        |facts| facts.looks_on = true,
        |facts| facts.agent_unsupported = false,
        |facts| facts.paused = false,
        |facts| facts.failed_on = Some(T0 - DAY),
        |facts| facts.looks_today = 11,
        |facts| facts.open_ideas = 4,
        |facts| facts.plan_used = None,
    ];
    for step in steps {
        let held = holding(&settings, &facts).unwrap();
        reasons.push((held.reason, held.until));
        step(&mut facts);
    }
    assert_eq!(
        reasons,
        [
            (HoldReason::NoLooks, None),
            (HoldReason::AgentNotSupported, None),
            (HoldReason::Paused, Some(T0 + 1)),
            (HoldReason::Failing, midnight),
            (HoldReason::DailyLimit, midnight),
            (HoldReason::IdeasWaiting, None),
            (HoldReason::PlanLimit, None),
        ]
    );
    assert_eq!(holding(&settings, &facts), None);
}
