//! A member that goes on with a group's work in its own chat hands nothing off
//! from there: the new turn would leave the group. A group has a chat of its own
//! by now, so that is work from before the update, of which a sub-agent reports.
//! An edited draft leaves the group from its chat of today too.

use super::*;
use crate::acp::session::DriverState;
use crate::crew::rooms::test_install;

#[path = "began_alone_tests.rs"]
mod began_alone_tests;

const REFUSED: &str = "group_work";

/// Ana, who may ask Ben anywhere, with turns that run until released.
fn ana_asks_ben() -> (Host, VecDeque<oneshot::Sender<()>>) {
    let host = host(&["ana", "ben"], Some("ana"));
    host.let_ask("ana", &["ben"]);
    let (turns, ends) = holds(8);
    host.agent("ana", turns);
    host.agent("ben", vec![]);
    (host, ends)
}

impl Host {
    fn may_ana_ask_ben(&self) -> Result<Turn, &'static str> {
        self.may_ana_ask_ben_in(&chat_of("ana"))
    }

    fn may_ana_ask_ben_in(&self, chat: &str) -> Result<Turn, &'static str> {
        let handed = self.engine.hand_off(chat, "ben", TITLE, "Hi");
        handed
            .map(|handed| handed.turn.unwrap())
            .map_err(|error| error.code())
    }

    async fn ana_is_free(&self) {
        self.wait("ana's chat", || !self.engine.sink.is_busy(&chat_of("ana")))
            .await;
    }

    /// Ana's own chat runs the turn `id`, which is work of its own unless the
    /// host goes on with the last one.
    async fn ana_runs(&self, id: &str) {
        self.ana_is_free().await;
        self.goes_on_in(&chat_of("ana"), "ana", id).await;
    }

    /// A turn of the group runs in Ana's own chat, as before the update.
    async fn old_group_turn(&self, text: &str) -> Turn {
        let store = &self.engine.store;
        let ana = target(&self.crew.state(), "ana").unwrap();
        let entries = store.post(GROUP, text, &[], vec![ana], None, now());
        let id = entries.unwrap()[1].id().to_string();
        store.claim(&id, now()).unwrap().unwrap();
        store.accepted(&id, &chat_of("ana")).unwrap().unwrap();
        self.ana_runs(&chat_turn_id(&id)).await;
        self.turn(&id)
    }

    async fn ends_old(&self, turn: &Turn, ends: &mut VecDeque<oneshot::Sender<()>>) {
        release(ends);
        self.ana_is_free().await;
        let store = &self.engine.store;
        let done = store.finish(&turn.id, TurnState::Running, End::Done(None), now());
        assert!(done.unwrap().is_some());
        self.engine.wake();
    }

    /// An old turn of the group that ended. Answers its id in Ana's own chat.
    async fn old_group_turn_ended(&self, ends: &mut VecDeque<oneshot::Sender<()>>) -> String {
        let turn = self.old_group_turn("Go").await;
        self.ends_old(&turn, ends).await;
        chat_turn_id(&turn.id)
    }

    fn hand_offs(&self) -> Vec<Turn> {
        self.engine.store.hand_offs(None, None, 10).unwrap()
    }
}

#[tokio::test]
async fn a_wake_for_a_groups_sub_agent_after_other_work_hands_nothing_off() {
    let (host, mut ends) = ana_asks_ben();
    let group = host.old_group_turn_ended(&mut ends).await;
    host.ana_runs("own-1").await;
    release(&mut ends);
    host.ana_is_free().await;

    host.engine
        .sink
        .wakes_for(&chat_of("ana"), "subagent-wake-1", group);
    host.ana_runs("subagent-wake-1").await;
    assert_eq!(host.may_ana_ask_ben().unwrap_err(), REFUSED);
    release(&mut ends);
    // So does what goes on with that wake.
    host.ana_runs("claude-limit-1").await;
    assert_eq!(host.may_ana_ask_ben().unwrap_err(), REFUSED);
    release(&mut ends);
    assert!(host.hand_offs().is_empty());

    // A wake for the user's own work still hands off, outside the group.
    host.ana_runs("own-2").await;
    release(&mut ends);
    host.ana_runs("subagent-wake-2").await;
    assert_eq!(host.may_ana_ask_ben().unwrap().group_id, None);
    release(&mut ends);
}

/// The chat's newest turn is of the same group, so nothing leaves it.
#[tokio::test]
async fn a_wake_after_another_turn_of_the_group_hands_off_in_the_group() {
    let (host, mut ends) = ana_asks_ben();
    let first = host.send("Go", &[]).remove(0);
    host.runs(&first).await;
    release(&mut ends);
    host.ended(&first.id).await;
    let newest = host.send("And this", &["ana"]).remove(0);
    host.runs(&newest).await;
    release(&mut ends);
    host.ended(&newest.id).await;

    let (chat, wake) = (group_chat_of("ana"), "subagent-wake-1");
    let sink = &host.engine.sink;
    sink.wakes_for(&chat, wake, chat_turn_id(&first.id));
    host.goes_on("ana", wake).await;
    let handed = host.may_ana_ask_ben_in(&chat).unwrap();
    assert_eq!(handed.group_id.as_deref(), Some(GROUP));
    assert_eq!(handed.from_turn_id, Some(newest.id));
    assert_eq!(handed.hop, 1);
    release(&mut ends);
    let replies = host.first(Cause::Replies).await;
    host.runs(&replies).await;
    release(&mut ends);
    host.ended(&replies.id).await;
}

/// The turn that hands it over is stored without a group, so what is handed off
/// from there would leave the group.
#[tokio::test]
async fn an_edited_draft_of_a_groups_turn_hands_nothing_off() {
    let (host, mut ends) = ana_asks_ben();
    let turn = host.send("Go", &[]).remove(0);
    host.runs(&turn).await;
    release(&mut ends);
    host.ended(&turn.id).await;
    let (group_chat, own_chat) = (group_chat_of("ana"), chat_of("ana"));
    let raised_in = |id: &str, chat: &str, turn: &str| {
        let entry = json!({
            "requestId": id, "agentId": "ana-agent", "sessionId": chat,
            "turnId": turn, "memberId": "ana", "createdAt": 1, "toolCallId": "call",
            "title": "Send", "options": [], "preview": "", "state": "pending"
        });
        let entry = serde_json::from_value(entry).unwrap();
        host.crew.requests.insert(entry).unwrap();
    };
    raised_in("perm-group", &group_chat, &chat_turn_id(&turn.id));
    raised_in("perm-own", &own_chat, "own-1");

    let edit = "crew-edit-perm-group";
    host.goes_on_in(&group_chat, "ana", edit).await;
    let refused = host.may_ana_ask_ben_in(&group_chat).unwrap_err();
    assert_eq!(refused, REFUSED);
    release(&mut ends);
    // Nor does a member that looks again at a request of it.
    host.goes_on_in(&group_chat, "ana", "crew-edit-perm-group~5")
        .await;
    let refused = host.may_ana_ask_ben_in(&group_chat).unwrap_err();
    assert_eq!(refused, REFUSED);
    release(&mut ends);
    // The request is gone, so nobody knows whose draft it was.
    host.ana_runs("crew-edit-gone").await;
    assert_eq!(host.may_ana_ask_ben().unwrap_err(), "no_turn");
    release(&mut ends);
    assert!(host.hand_offs().is_empty());

    host.ana_runs("crew-edit-perm-own").await;
    assert_eq!(host.may_ana_ask_ben().unwrap().group_id, None);
    release(&mut ends);
}

/// It calls the tool as the member, and nobody can tell them apart.
#[tokio::test]
async fn nothing_leaves_the_group_while_its_sub_agent_runs_in_the_members_agent() {
    let (host, mut ends) = ana_asks_ben();
    let _installed = test_install::install(Arc::clone(&host.engine));
    let chat = chat_of("ana");
    let mut agent = DriverState::new();
    let turn = host.old_group_turn("Go").await;
    agent.register_subagent(&chat, "helper").unwrap();
    agent.register_subagent("helper", "nested").unwrap();
    host.ends_old(&turn, &mut ends).await;

    host.ana_runs("own-1").await;
    agent.register_subagent(&chat, "of-own").unwrap();
    let handed = host.engine.hand_off(&chat, "ben", TITLE, "Hi");
    let told = handed.map(|_| ()).unwrap_err().to_string();
    assert!(told.contains("once that sub-agent has ended"), "{told}");
    assert_eq!(host.may_ana_ask_ben().unwrap_err(), REFUSED);
    agent.end_subagent("helper").unwrap();
    assert_eq!(host.may_ana_ask_ben().unwrap_err(), REFUSED, "nested runs");
    release(&mut ends);
    host.ana_is_free().await;
    assert!(host.hand_offs().is_empty());

    // In another turn of its group the hand-off stays there.
    let turn = host.old_group_turn("And this").await;
    let handed = host.may_ana_ask_ben().unwrap();
    assert_eq!(handed.group_id.as_deref(), Some(GROUP));
    host.ends_old(&turn, &mut ends).await;
    let replies = host.first(Cause::Replies).await;
    host.runs(&replies).await;
    release(&mut ends);
    host.ended(&replies.id).await;

    host.ana_runs("own-2").await;
    assert_eq!(host.may_ana_ask_ben().unwrap_err(), REFUSED);
    agent.end_subagent("nested").unwrap();
    assert_eq!(host.may_ana_ask_ben().unwrap().group_id, None);
    agent.resume_subagent("helper").unwrap();
    assert_eq!(host.may_ana_ask_ben().unwrap_err(), REFUSED);
    // The agent stopped, and its sub-agents with it.
    drop(agent);
    assert_eq!(host.may_ana_ask_ben().unwrap().group_id, None);
    release(&mut ends);
}
