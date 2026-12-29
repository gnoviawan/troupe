//! For which turn of a member's chat a native sub-agent works: one of the
//! member's own agent, and one that a `subagent_start` run started itself. The
//! chat may do other work by the time such a sub-agent starts or runs again.

use std::sync::Arc;

use parking_lot::Mutex;
use serde_json::json;

use super::native_subagents::{route_session_update, SessionRoute};
use super::{ChildOrigin, DriverState};
use crate::acp::events::EVENT_PROMPT_COMPLETE;
use crate::acp::orchestrator::work_turn_tests::{rooms_of, turn_of};
use crate::acp::work_turn::WorkTurn;
use crate::crew::rooms::{test_install, RoomsSink};
use crate::crew::{CrewGroup, CrewStore};
use crate::web::prompt_turn::TurnOrigin;
use crate::web::sink::AcpEvent;
use crate::web::EventSink;

pub(super) const CHAT: &str = "chat-native-work";
pub(super) const RUN: &str = "sess-run";
pub(super) const CHILD: &str = "sess-child";
pub(super) const NESTED: &str = "sess-nested";
pub(super) const ALONE: &str = "idea-1-self";

/// A member in three groups, with a turn of each.
pub(super) struct Member {
    crew: Arc<CrewStore>,
    sink: Arc<RoomsSink>,
    one: String,
    two: String,
    /// Of a group on "Just do it".
    free: String,
    _installed: test_install::Installed,
    _dir: tempfile::TempDir,
}

impl Member {
    pub(super) fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let crew = Arc::new(CrewStore::open(dir.path()));
        let (engine, sink) = rooms_of(&crew, dir.path(), CHAT);
        for (id, approvals) in [("one", "ask"), ("two", "ask"), ("free", "allowAll")] {
            set_approvals(&crew, id, approvals);
        }
        Self {
            sink,
            one: turn_of(&crew, &engine, "one"),
            two: turn_of(&crew, &engine, "two"),
            free: turn_of(&crew, &engine, "free"),
            crew,
            _installed: test_install::install(engine),
            _dir: dir,
        }
    }

    pub(super) fn turns(&self) -> [&str; 3] {
        [&self.one, &self.two, &self.free].map(String::as_str)
    }

    /// The group `id` has `approvals` from here on.
    pub(super) fn sets(&self, id: &str, approvals: &str) {
        set_approvals(&self.crew, id, approvals);
    }

    /// The member's chat starts `turn`, and nothing from before counts for it.
    pub(super) fn begins(&self, turn: &str) {
        for turn in ["own-before-1", "own-before-2", turn] {
            self.takes(turn);
        }
    }

    /// The member's chat starts `turn`.
    pub(super) fn takes(&self, turn: &str) {
        self.sink
            .note_prompt_accepted(CHAT, Some(turn), TurnOrigin::Host);
    }

    /// The turn `turn` of the member's chat is over.
    pub(super) fn ends(&self, turn: &str) {
        let payload = json!({ "sessionId": CHAT, "turnId": turn, "stopReason": "end_turn" });
        self.sink.emit(&AcpEvent {
            type_: EVENT_PROMPT_COMPLETE,
            sid: Some(CHAT.to_string()),
            payload,
        });
    }
}

fn set_approvals(crew: &CrewStore, id: &str, approvals: &str) {
    let group = json!({
        "id": id, "name": id, "members": ["ana"], "approvals": approvals
    });
    let group: CrewGroup = serde_json::from_value(group).unwrap();
    crew.upsert_group(group).unwrap();
}

/// `parent` tells of its sub-agent `child`, which is new or in `state` now.
pub(super) fn tells(driver: &Mutex<DriverState>, parent: &str, child: &str, state: Option<&str>) {
    let mut update = json!({ "sessionUpdate": "subagent_update", "sessionId": child });
    if let Some(state) = state {
        update["state"] = json!({ "state": state });
    }
    let params = json!({ "sessionId": parent, "update": update });
    match route_session_update(driver, &params, 1) {
        SessionRoute::Claimed(updates) => assert!(!updates.is_empty(), "{child} {state:?}"),
        SessionRoute::PassThrough => panic!("not claimed: {child} {state:?}"),
    }
}

pub(super) fn work_of(driver: &Mutex<DriverState>, session: &str) -> String {
    driver.lock().subagent_work(session).expect("some work")
}

/// A `subagent_start` run of the member's chat that does `work`.
pub(super) fn run_of(work: WorkTurn) -> ChildOrigin {
    ChildOrigin {
        root_session_id: CHAT.to_string(),
        parent_session_id: CHAT.to_string(),
        parent_dispatch_id: None,
        dispatch_id: "termul-subagent:run".to_string(),
        depth: 1,
        auto_approve: false,
        work,
    }
}

/// Nobody gave the run more to do, so it still counts for what began it. It
/// starts its sub-agent as Codex does: first without a state.
#[tokio::test]
async fn a_run_keeps_its_work_when_its_own_sub_agent_starts_or_runs_again() {
    let member = Member::new();
    let [one, two, free] = member.turns();
    for (began, by_then) in [
        (ALONE, one),
        (one, two),
        (one, free),
        (free, one),
        ("own-1", one),
    ] {
        member.begins(began);
        let run = WorkTurn::of_chat(CHAT);
        let driver = Mutex::new(DriverState::new());
        driver.lock().seed_child_route(&run_of(run.clone()), RUN);
        member.takes(by_then);
        for state in [
            None,
            Some("running"),
            Some("idle"),
            Some("running"),
            Some("unknown"),
            Some("running"),
        ] {
            tells(&driver, RUN, CHILD, state);
            let said = format!("{began}, then {by_then}: {state:?}");
            assert_eq!(run.get().as_deref(), Some(began), "{said}");
            assert_eq!(work_of(&driver, RUN), began, "{said}");
            assert_eq!(work_of(&driver, CHILD), began, "{said}");
        }
    }
}

/// The parent was done, its own sub-agent was not. That one counts for the new
/// work once the parent has more for it too. Between two groups the one that
/// asks wins. Once it is done the parent goes on with what it did.
#[tokio::test]
async fn a_nested_sub_agent_that_still_runs_keeps_its_work_when_its_parent_gets_more() {
    let member = Member::new();
    let [one, two, free] = member.turns();
    for (began, more, then, last) in [
        (free, one, one, one),
        (one, free, one, one),
        (one, two, two, two),
        (ALONE, one, one, ALONE),
        ("own-1", free, free, free),
    ] {
        member.begins(began);
        let driver = Mutex::new(DriverState::new());
        tells(&driver, CHAT, CHILD, Some("running"));
        tells(&driver, CHILD, NESTED, Some("running"));
        tells(&driver, CHAT, CHILD, Some("idle"));
        member.takes(more);
        tells(&driver, CHAT, CHILD, Some("running"));
        let said = format!("{began}, then {more}");
        assert_eq!(work_of(&driver, CHILD), then, "{said}");
        assert_eq!(work_of(&driver, NESTED), began, "{said}");

        tells(&driver, CHILD, NESTED, Some("idle"));
        tells(&driver, CHILD, NESTED, Some("running"));
        assert_eq!(work_of(&driver, NESTED), last, "{said}");
        assert_eq!(work_of(&driver, CHILD), last, "{said}");
    }
}

/// The chat's agent can give more to a sub-agent that another one started, and
/// the host does not see which of the two did. So the stricter work counts.
#[tokio::test]
async fn a_nested_sub_agent_that_gets_more_counts_for_the_stricter_work() {
    let member = Member::new();
    let [one, two, free] = member.turns();
    for (of_parent, of_chat, then) in [
        (free, one, one),
        ("own-1", one, one),
        ("own-1", ALONE, ALONE),
        (free, ALONE, ALONE),
        (one, ALONE, ALONE),
        (ALONE, one, ALONE),
        (one, free, one),
        (one, two, one),
        ("own-1", free, free),
        (free, "own-1", free),
    ] {
        for parent_is in ["idle", "running", "gone"] {
            member.begins(of_parent);
            let driver = Mutex::new(DriverState::new());
            tells(&driver, CHAT, CHILD, Some("running"));
            tells(&driver, CHILD, NESTED, Some("running"));
            if parent_is != "running" {
                tells(&driver, CHAT, CHILD, Some("idle"));
            }
            if parent_is == "gone" {
                // The oldest route that ended makes room.
                for i in 0..1024 {
                    let mut driver = driver.lock();
                    if driver.subagent_route(CHILD).is_none() {
                        break;
                    }
                    driver.register_subagent(CHAT, &format!("more-{i}"));
                }
                assert!(driver.lock().subagent_route(CHILD).is_none());
            }
            tells(&driver, CHILD, NESTED, Some("idle"));
            member.takes(of_chat);
            tells(&driver, CHILD, NESTED, Some("running"));
            let said = format!("{of_parent}, then {of_chat}, the parent is {parent_is}");
            assert_eq!(work_of(&driver, NESTED), then, "{said}");
            if parent_is != "gone" {
                assert_eq!(work_of(&driver, CHILD), of_parent, "{said}");
            }
        }
    }
}

/// One without a state, or that got lost, was not done. The host cannot tell
/// whether it got more, so other work counts only when that is stricter.
#[tokio::test]
async fn a_sub_agent_that_was_not_done_counts_for_the_stricter_work_when_seen_again() {
    let member = Member::new();
    let [one, two, free] = member.turns();
    for (began, by_then, seen) in [
        (free, one, one),
        ("own-1", ALONE, ALONE),
        (one, ALONE, ALONE),
        (ALONE, one, ALONE),
        (one, two, one),
        ("own-1", free, "own-1"),
    ] {
        member.begins(began);
        let driver = Mutex::new(DriverState::new());
        tells(&driver, CHAT, CHILD, None);
        member.takes(by_then);
        for state in ["running", "unknown", "running"] {
            tells(&driver, CHAT, CHILD, Some(state));
            let said = format!("{began}, then {by_then}: {state}");
            assert_eq!(work_of(&driver, CHILD), seen, "{said}");
        }
        // Done first and lost after that, it did get more. The chat may go
        // on with what it began alone.
        for state in ["idle", "unknown", "running"] {
            tells(&driver, CHAT, CHILD, Some(state));
        }
        let then = if began == ALONE { ALONE } else { by_then };
        assert_eq!(work_of(&driver, CHILD), then);
    }

    // Its parent may have given it more too, and the chat went on since.
    member.begins(free);
    let driver = Mutex::new(DriverState::new());
    tells(&driver, CHAT, CHILD, Some("running"));
    tells(&driver, CHILD, NESTED, Some("running"));
    tells(&driver, CHAT, CHILD, Some("idle"));
    member.takes(one);
    tells(&driver, CHAT, CHILD, Some("running"));
    member.takes("own-1");
    for state in ["unknown", "running"] {
        tells(&driver, CHILD, NESTED, Some(state));
    }
    assert_eq!(work_of(&driver, NESTED), one);
}
