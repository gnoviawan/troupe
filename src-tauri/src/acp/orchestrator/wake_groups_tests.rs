#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Wakes of a crew member's chat, whose sub-agents work for groups and for the
//! member itself. Each wake is for one of them and has its rule. On one
//! thread, where the rooms are installed.

use std::sync::Arc;
use std::time::Duration;

use agent_client_protocol::schema::v1::{ContentBlock, SessionMode, SessionModeId};
use tokio::runtime::Handle;

use super::mailbox::TakenBatch;
use super::wake_owed_tests::{
    is_owed, old_entry, restarted, run, until_told, write_ledger, OTHER_RUN, REASON, RUN,
};
use super::wake_tests::{WakeHarness, CHAT};
use super::*;
use crate::acp::events::{fan_out, ModeUpdateEvent, EVENT_MODE_UPDATE};
use crate::acp::orchestrator::work_turn_tests::rooms_of;
use crate::acp::orchestrator::SubagentApprovals;
use crate::acp::{AcpManager, AgentId, SessionPersistence, SessionRegistration};
use crate::crew::rooms::model::{chat_turn_id, Entry, Target};
use crate::crew::rooms::{
    asks_first, chat_turn_of, test_install, turn_asks_for, AsksFor, RoomsEngine, RoomsSink, WorkFor,
};
use crate::crew::{CrewGroup, CrewStore};
use crate::web::WsRelaySink;

/// Ana, whose chat is [`CHAT`], in the groups `one` and `two`.
struct Groups {
    crew: Arc<CrewStore>,
    engine: Arc<RoomsEngine>,
    sink: Arc<RoomsSink>,
    _installed: test_install::Installed,
    _dir: tempfile::TempDir,
}

impl Groups {
    fn open() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let crew = Arc::new(CrewStore::open(dir.path()));
        let (engine, sink) = rooms_of(&crew, dir.path(), CHAT);
        let groups = Self {
            crew,
            sink,
            _installed: test_install::install(Arc::clone(&engine)),
            engine,
            _dir: dir,
        };
        for group in ["one", "two"] {
            groups.set(group, SubagentApprovals::Ask);
        }
        groups
    }

    fn set(&self, group: &str, approvals: SubagentApprovals) {
        let group = serde_json::json!({ "id": group, "name": group, "members": ["ana"] });
        let mut group: CrewGroup = serde_json::from_value(group).unwrap();
        group.approvals = approvals;
        self.crew.upsert_group(group).unwrap();
    }

    /// A turn of `group`, as Ana's chat names it.
    fn turn(&self, group: &str) -> String {
        let hire = self.crew.state().member("ana").unwrap().created_at;
        let target = Target {
            member_id: "ana".to_string(),
            name: "Ana".to_string(),
            hire: i64::try_from(hire).unwrap(),
        };
        let store = self.engine.store();
        let posted = store.post(group, "Go", &[], vec![target], None, 1);
        let turn = posted.unwrap().into_iter().find_map(|entry| match entry {
            Entry::Turn(turn) => Some(chat_turn_id(&turn.id)),
            Entry::Message(_) => None,
        });
        turn.unwrap()
    }

    /// The chat takes the turn `turn`. Answers what it works for then, which
    /// is what the host said of it before.
    fn takes(&self, turn: &str, origin: TurnOrigin) -> (String, Option<AsksFor>) {
        let asks_for = turn_asks_for(CHAT, Some(turn), origin);
        self.sink.note_prompt_accepted(CHAT, Some(turn), origin);
        let works_for = chat_turn_of(CHAT).unwrap();
        assert_eq!(asks_first(&works_for), asks_for.is_some(), "{turn}");
        (works_for, asks_for)
    }
}

fn message(run: &str, text: &str, work: &str) -> WakeNotice {
    WakeNotice::Message {
        run: WakeRun {
            run_id: RunId(run.to_string()),
            title: "Run".to_string(),
            agent_name: "Codex".to_string(),
            agent_id: "agent-child".to_string(),
            config_id: None,
            work: WorkTurn::new(Some(work.to_string())),
        },
        message: text.to_string(),
    }
}

/// The texts of a batch.
fn texts(notices: &[WakeNotice]) -> Vec<&str> {
    let texts = notices.iter().map(|notice| match notice {
        WakeNotice::Message { message, .. } => message.as_str(),
        _ => panic!("a message"),
    });
    texts.collect()
}

/// The end of a run that worked for a turn is owed when the host stops, and
/// goes out from the next one. The turn is empty when no host saved it.
async fn wake_after_a_restart(h: &WakeHarness, works: &[(&str, &str)]) -> Vec<String> {
    let entry = |(run, work): &(&str, &str)| {
        let mut entry = old_entry(run, "Overnight run", "running");
        if !work.is_empty() {
            entry["workTurn"] = (*work).into();
        }
        entry
    };
    write_ledger(h, works.iter().map(entry).collect());
    let engine = restarted(h, None);
    for (run, _) in works {
        let run = RunId((*run).to_string());
        engine.fail_interrupted(&run, None, REASON).await;
    }
    drop(engine);
    let engine = restarted(h, Some(Arc::clone(&h.relay)));
    until_told(h, &engine).await;
    let mut turns = Vec::new();
    for (turn, _) in h.wait_for_wakes(works.len()).await {
        turns.push(turn);
    }
    turns
}

#[tokio::test]
async fn a_wake_after_a_restart_has_the_rule_of_the_groups_turn() {
    for approvals in [SubagentApprovals::Ask, SubagentApprovals::AllowAll] {
        let groups = Groups::open();
        groups.set("one", approvals);
        let turn = groups.turn("one");
        // The user writes to the member before the wake goes out.
        assert_eq!(groups.takes("own-1", TurnOrigin::User).1, None);
        let h = WakeHarness::with_turns(vec![]);
        let wake = wake_after_a_restart(&h, &[(RUN, turn.as_str())]).await;
        assert!(!is_owed(&h, run().as_str()));
        let (works_for, asks_for) = groups.takes(&wake[0], TurnOrigin::Host);
        assert_eq!(works_for, turn);
        let expected = match approvals {
            SubagentApprovals::Ask => Some(AsksFor::Group("one".to_string())),
            SubagentApprovals::AllowAll => None,
        };
        assert_eq!(asks_for, expected);
    }
}

#[tokio::test]
async fn a_wake_for_the_members_own_sub_agent_does_not_make_it_ask() {
    let own = [(RUN, "own-1")];
    // The host knows of no work of the chat.
    let groups = Groups::open();
    let h = WakeHarness::with_turns(vec![]);
    let wake = wake_after_a_restart(&h, &own).await;
    let works_for = groups.takes(&wake[0], TurnOrigin::Host);
    assert_eq!(works_for, ("own-1".to_string(), None));
    drop(groups);

    // The chat did a group's work since.
    let groups = Groups::open();
    let turn = groups.turn("one");
    assert!(groups.takes(&turn, TurnOrigin::Host).1.is_some());
    let h = WakeHarness::with_turns(vec![]);
    let wake = wake_after_a_restart(&h, &own).await;
    let works_for = groups.takes(&wake[0], TurnOrigin::Host);
    assert_eq!(works_for, ("own-1".to_string(), None));
}

/// An older host did not save what a run worked for. That may have been a
/// group, whatever the chat did since.
#[tokio::test]
async fn a_wake_for_a_sub_agent_of_unknown_work_asks() {
    let groups = Groups::open();
    assert_eq!(groups.takes("own-1", TurnOrigin::User).1, None);
    let h = WakeHarness::with_turns(vec![]);
    let wake = wake_after_a_restart(&h, &[(RUN, "")]).await;
    let unknown = (wake[0].clone(), Some(AsksFor::Unknown));
    assert_eq!(groups.takes(&wake[0], TurnOrigin::Host), unknown);
    // What goes on with it has the same rule.
    let moved = groups.takes("claude-limit-1", TurnOrigin::Host);
    assert_eq!(moved, unknown);
    assert_eq!(groups.takes("own-2", TurnOrigin::User).1, None);
}

#[tokio::test]
async fn sub_agents_of_two_groups_report_in_a_wake_each() {
    let groups = Groups::open();
    let (one, two) = (groups.turn("one"), groups.turn("two"));
    let h = WakeHarness::with_turns(vec![]);
    let works = [(RUN, one.as_str()), (OTHER_RUN, two.as_str())];
    let wakes = wake_after_a_restart(&h, &works).await;
    assert_eq!(wakes.len(), 2);
    let named: Vec<String> = h
        .recorded_wakes()
        .await
        .into_iter()
        .map(|(_, text)| text)
        .collect();
    assert!(named[0].contains(RUN) != named[0].contains(OTHER_RUN));
    assert!(named[1].contains(RUN) != named[1].contains(OTHER_RUN));
}

#[test]
fn a_wake_has_what_is_for_one_group_or_for_none() {
    let for_whom: ForWhom = [
        ("crew-1", WorkFor::Group("one".to_string())),
        ("crew-2", WorkFor::Group("two".to_string())),
        ("crew-3", WorkFor::Group("one".to_string())),
        ("own-1", WorkFor::NoGroup),
        ("own-2", WorkFor::NoGroup),
        ("crew-lost", WorkFor::Unknown),
    ]
    .map(|(turn, whom)| (turn.to_string(), whom))
    .into();
    let wake = WakeRegistry::new();
    for (text, work) in [
        ("a", "crew-1"),
        ("b", "own-1"),
        ("c", "crew-2"),
        ("d", "crew-3"),
        ("e", "own-2"),
        ("f", "crew-lost"),
        ("g", "came-since"),
        ("h", "crew-1"),
    ] {
        wake.enqueue(CHAT, message("sub-live", text, work));
    }
    let mut batches = Vec::new();
    while wake.begin_delivery(CHAT) {
        let taken = wake.take_for_delivery(CHAT, &for_whom).unwrap();
        wake.clear_if_in_flight(CHAT, &taken.turn_id);
        batches.push(texts(&taken.notices).concat());
    }
    assert_eq!(batches, ["adh", "be", "c", "f", "g"]);
}

/// The chat of one group cannot ask, which is no reason to keep the member's
/// own updates.
#[test]
fn a_refused_wake_waits_aside_until_something_changes() {
    let for_whom: ForWhom = [
        ("crew-1", WorkFor::Group("one".to_string())),
        ("own-1", WorkFor::NoGroup),
    ]
    .map(|(turn, whom)| (turn.to_string(), whom))
    .into();
    let wake = WakeRegistry::new();
    let take = || {
        assert!(wake.begin_delivery(CHAT));
        wake.take_for_delivery(CHAT, &for_whom).unwrap()
    };
    let refuse =
        |taken: TakenBatch| wake.set_aside(CHAT, &taken.turn_id, taken.notices, taken.streak_epoch);
    wake.enqueue(CHAT, message("sub-1", "group", "crew-1"));
    wake.enqueue(CHAT, message("sub-2", "own", "own-1"));
    let group = take();
    assert_eq!(texts(&group.notices), ["group"]);
    assert!(refuse(group), "the others are left");
    let own = take();
    assert_eq!(texts(&own.notices), ["own"]);
    // The end of that wake is no reason to ask the chat again.
    assert!(!wake.on_prompt_complete(CHAT, Some(&own.turn_id)));
    assert!(!wake.begin_delivery(CHAT));
    assert_eq!(wake.pending_count(CHAT), 1);

    // The end of another turn is, and so is another update.
    assert!(wake.on_prompt_complete(CHAT, Some("own-2")));
    assert!(!refuse(take()));
    wake.enqueue(CHAT, message("sub-1", "more", "crew-1"));
    let both = take();
    assert_eq!(texts(&both.notices), ["group", "more"]);
    assert!(!refuse(both));
    assert_eq!(wake.streak(CHAT), 1, "a refused wake does not count");
}

/// A member set to "Ask me first", whose agent never answers the switch.
#[tokio::test]
async fn a_stopped_wake_keeps_its_updates_for_later() {
    let (member, chat) = ("wake-stopped", "wake-stopped-chat");
    let agent = AgentId("wake-stopped-agent".to_string());
    let store = crate::crew::installed_for_test();
    let view = store.upsert_member(crate::crew::test_member(member), None);
    let hire = view.unwrap().state.member(member).unwrap().created_at;
    let id = crate::crew::MemberId::parse(member).unwrap();
    store.set_member_chat(&id, hire, Some(chat)).unwrap();

    let dir = tempfile::tempdir().unwrap();
    let history = SessionPersistence::open(dir.path().join("sessions"));
    let history = history.await.unwrap();
    let registration = SessionRegistration {
        session_id: chat.to_string(),
        runtime_agent_id: Some(agent.0.clone()),
        cwd: dir.path().to_path_buf(),
        ..Default::default()
    };
    history.register_session(registration).await.unwrap();
    let relay = Arc::new(WsRelaySink::with_persistence(8, history.clone()));
    let acp = Arc::new(AcpManager::with_persistence(vec![relay.clone()], history));
    let event = ModeUpdateEvent {
        agent_id: agent.clone(),
        session_id: SessionId(chat.to_string()),
        current_mode_id: SessionModeId::new("bypassPermissions"),
        available_modes: ["default", "bypassPermissions"]
            .map(|id| SessionMode::new(id, id))
            .to_vec(),
    };
    fan_out(acp.sinks(), Some(chat), EVENT_MODE_UPDATE, &event);
    let engine = OrchestratorEngine::new(
        Arc::clone(&acp),
        dir.path().to_path_buf(),
        None,
        Handle::current(),
    );
    let engine = Arc::new(engine.with_relay(Arc::clone(&relay)));
    let (mut asked, sent) = acp.install_agent_that_never_switches(agent.clone(), chat);

    engine
        .wake
        .enqueue(chat, message("sub-1", "The build is green", "own-1"));
    engine.on_prompt_resolved(chat);
    let mode = tokio::time::timeout(Duration::from_secs(5), asked.recv()).await;
    assert_eq!(mode.unwrap().as_deref(), Some("default"));
    acp.cancel_prompt(&agent, SessionId(chat.to_string()))
        .await
        .unwrap();
    let until = |what: &'static str, done: Box<dyn Fn() -> bool>| async move {
        for _ in 0..500 {
            if done() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("never came: {what}");
    };
    let waiting = Arc::clone(&engine);
    let is_back = move || waiting.wake.pending_count(chat) == 1;
    until("the update waits again", Box::new(is_back)).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(asked.try_recv().is_err(), "nobody tries it again by itself");
    assert_eq!(*sent.lock(), 0);

    // The chat's next turn ends, on an agent that does switch.
    let prompts = acp.install_scripted_agent(agent, chat, vec![]);
    engine.on_root_prompt_complete(chat, Some("own-2"));
    let got = Arc::clone(&prompts);
    until("the wake", Box::new(move || !got.lock().is_empty())).await;
    let prompts = prompts.lock();
    let [ContentBlock::Text(text), ..] = prompts[0].as_slice() else {
        panic!("a text");
    };
    assert!(text.text.contains("The build is green"), "{}", text.text);
}

/// Nobody would read them, and no turn starts in that chat again.
#[tokio::test]
async fn the_updates_for_a_chat_that_takes_no_new_turn_are_dropped() {
    let chat = "chat-wake-of-a-group";
    crate::crew::place::test_place_chat("wake-raka", chat);
    let h = WakeHarness::with_turns(vec![]);
    let report = |text: &str| message("run-1", text, "own-1");
    // No agent has the chat now, so its updates wait.
    h.engine
        .enqueue_and_deliver(chat.to_string(), report("one"));
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(h.engine.wake.has_mailbox(chat));

    let crew = crate::crew::installed_for_test();
    crew.delete_group("wake-raka-shop").unwrap();
    h.engine
        .enqueue_and_deliver(chat.to_string(), report("two"));
    for _ in 0..300 {
        if !h.engine.wake.has_mailbox(chat) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("the updates still wait");
}
