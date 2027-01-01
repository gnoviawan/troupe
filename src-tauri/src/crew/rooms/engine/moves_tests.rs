//! Turns the host starts to go on with a member's work: after a sub-agent
//! reported, and after the chat moved to another account.

use super::*;
use crate::web::prompt_turn::PromptTurnError;
use crate::web::sink::EventSink;

#[path = "group_mode_tests.rs"]
mod group_mode_tests;
#[path = "group_work_tests.rs"]
mod group_work_tests;
#[path = "hearing_tests.rs"]
mod hearing_tests;
#[path = "late_tests.rs"]
mod late_tests;
#[path = "live_tests.rs"]
mod live_tests;
#[path = "moved_work_tests.rs"]
mod moved_work_tests;
#[path = "outside_tests.rs"]
mod outside_tests;
#[path = "read_mark_tests.rs"]
mod read_mark_tests;

impl Host {
    /// The host goes on with what the member did last, in the turn `id`.
    async fn goes_on(&self, member: &str, id: &str) {
        self.goes_on_in(&self.works_in(member), member, id).await;
    }

    pub(super) async fn goes_on_in(&self, chat: &str, member: &str, id: &str) {
        drop(self.start_going_on(chat, member, id));
        self.wait("the turn that goes on", || {
            self.engine.sink.running_turn(chat).as_deref() == Some(id)
        })
        .await;
    }

    /// [`Self::goes_on`] without waiting for the turn to run.
    fn start_going_on(&self, chat: &str, member: &str, id: &str) -> tokio::task::JoinHandle<()> {
        let (acp, relay) = (Arc::clone(&self.acp), Arc::clone(&self.relay));
        let (chat, agent) = (chat.to_string(), agent_of(member));
        let turn = id.to_string();
        tokio::spawn(async move {
            loop {
                let blocks = vec![ContentBlock::Text(TextContent::new("Go on"))];
                let request = PromptTurnRequest {
                    agent_id: agent.clone(),
                    session_id: SessionId(chat.clone()),
                    content: blocks.clone(),
                    record_content: blocks,
                    turn_id: Some(turn.clone()),
                    origin: TurnOrigin::Host,
                };
                match run_prompt_turn(&acp, &relay, request).await {
                    // The turn before it is not quite over.
                    Err(PromptTurnError::Busy { .. }) => {
                        tokio::time::sleep(Duration::from_millis(5)).await;
                    }
                    _ => return,
                }
            }
        })
    }

    /// Cuts the member's turn off as an account move does.
    async fn begin_move(&self, member: &str) -> crate::acp::manager::HostMove {
        let chat = SessionId(self.works_in(member));
        let moving = self.acp.begin_host_move(&chat).await;
        self.acp
            .cancel_prompt(&agent_of(member), chat.clone())
            .await
            .unwrap();
        self.wait("the cut", || {
            self.engine.sink.running_turn(&chat.0).is_none()
        })
        .await;
        moving
    }
}

/// Each member's sub-agent reports after its turn, and the turn that wakes it
/// hands work back.
#[tokio::test]
async fn members_that_go_on_after_their_turns_still_reach_the_cap() {
    let host = host(&["ana", "ben"], None);
    host.let_ask("ana", &["ben"]);
    host.let_ask("ben", &["ana"]);
    let (turns, mut ana_ends) = holds(4);
    let ana = host.agent("ana", turns);
    let (turns, mut ben_ends) = holds(4);
    host.agent("ben", turns);

    host.own_turn("ana");
    host.wait("ana's own turn", || {
        host.engine.sink.running_turn(&chat_of("ana")).is_some()
    })
    .await;
    let one = host.asked("ana", "ben");
    host.runs(&one).await;
    release(&mut ben_ends);
    host.ended(&one.id).await;

    host.goes_on("ben", "subagent-wake-1").await;
    let two = host.asked("ben", "ana");
    assert_eq!(
        (two.hop, two.request_id.as_str()),
        (2, one.request_id.as_str())
    );
    assert_eq!(two.from_turn_id.as_ref(), Some(&one.id));
    assert_eq!(two.from_chat_turn_id.as_deref(), Some("subagent-wake-1"));
    release(&mut ana_ends);
    host.runs(&two).await;
    release(&mut ana_ends);
    host.ended(&two.id).await;

    host.goes_on("ana", "subagent-wake-2").await;
    let three = host.asked("ana", "ben");
    assert_eq!((three.hop, &three.request_id), (3, &one.request_id));
    release(&mut ana_ends);
    release(&mut ben_ends);
    host.runs(&three).await;
    release(&mut ben_ends);
    host.ended(&three.id).await;

    host.goes_on("ben", "subagent-wake-3").await;
    let refused = host.hand_off("ben", "ana");
    assert_eq!(refused.refused, Some(Refused::HopCap));
    release(&mut ben_ends);
    release(&mut ana_ends);
    host.quiet().await;
    assert_eq!(times(&ana, "They stopped after 3 hand-offs."), 1);
}

/// Ben's reply went to ana with the end of his turn. What a sub-agent brings
/// later reaches her only when he hands it over.
#[tokio::test]
async fn a_member_may_hand_back_once_its_turn_has_ended() {
    let host = host(&["ana", "ben"], Some("ana"));
    let (turns, mut ana_ends) = holds(1);
    host.agent("ana", turns);
    let (turns, mut ben_ends) = holds(2);
    host.agent("ben", turns);
    let asker = host.send("Go", &[]).remove(0);
    host.runs(&asker).await;
    let to_ben = host.asked("ana", "ben");
    host.runs(&to_ben).await;
    let refused = host.hand_off("ben", "ana");
    assert_eq!(refused.refused, Some(Refused::WaitsForYou));
    release(&mut ben_ends);
    host.ended(&to_ben.id).await;

    host.goes_on("ben", "subagent-wake-1").await;
    let back = host.asked("ben", "ana");
    assert_eq!(back.from_turn_id.as_ref(), Some(&to_ben.id));
    release(&mut ben_ends);
    release(&mut ana_ends);
    host.quiet().await;
    assert_eq!(host.turn(&back.id).state, TurnState::Done);
}

#[tokio::test]
async fn a_turn_that_goes_on_with_unknown_work_hands_nothing_off() {
    let host = host(&["ana", "ben"], None);
    host.let_ask("ana", &["ben"]);
    let (turns, _ends) = holds(1);
    host.agent("ana", turns);
    // The host restarted since the turn this one goes on with.
    host.goes_on("ana", "subagent-wake-1").await;
    assert_eq!(host.hand_off_error("ana", "ben", TITLE, "Hi"), "no_turn");
    let stored = host.engine.store.hand_offs(None, None, 10).unwrap();
    assert!(stored.is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_turn_goes_on_when_its_chat_moves_to_another_account() {
    let host = host_with_history(&["ana", "ben"], "ana").await;
    let (turns, mut ana_ends) = holds(2);
    let ana = host.agent("ana", turns);
    let (turns, mut ben_ends) = holds(2);
    host.agent("ben", turns);
    let asker = host.send("Go", &[]).remove(0);
    host.runs(&asker).await;
    let first = host.asked("ana", "ben");
    host.runs(&first).await;

    let moving = host.begin_move("ana").await;
    host.goes_on("ana", "claude-limit-1").await;
    drop(moving);
    assert_eq!(host.turn(&asker.id).state, TurnState::Running);
    assert_eq!(host.turn(&first.id).state, TurnState::Running);
    let second = host.asked("ana", "ben");
    assert_eq!(second.from_turn_id.as_ref(), Some(&asker.id));
    assert_eq!(second.hop, 1);
    host.say("ana", "Said on the other account");
    // The turn that was cut off is spent.
    ana_ends.pop_front();
    release(&mut ana_ends);
    let ended = host.ended(&asker.id).await;
    assert_eq!(ended.state, TurnState::Done);
    assert_eq!(ended.text.as_deref(), Some("Said on the other account"));

    release(&mut ben_ends);
    release(&mut ben_ends);
    host.quiet().await;
    assert_eq!(host.because(Cause::Replies).len(), 1);
    assert_eq!(times(&ana, "Replies · Launch"), 1);
}

#[tokio::test]
async fn a_move_that_fails_ends_the_turn_and_a_stop_ends_what_goes_on() {
    let host = host(&["ana", "ben"], Some("ana"));
    let (turns, _ana_ends) = holds(3);
    host.agent("ana", turns);
    let (turns, mut ben_ends) = holds(1);
    host.agent("ben", turns);
    let asker = host.send("Go", &[]).remove(0);
    host.runs(&asker).await;
    let asked = host.asked("ana", "ben");
    host.runs(&asked).await;
    drop(host.begin_move("ana").await);
    let failed = host.ended(&asker.id).await;
    assert_eq!(failed.state, TurnState::Failed);
    assert_eq!(failed.reason.as_deref(), Some("account_move_failed"));
    assert_eq!(host.turn(&asked.id).state, TurnState::Running);

    // Stopped while the chat has no turn: the next one is cancelled.
    let again = host.engine.retry(&asker.id, None).unwrap();
    host.runs(&again).await;
    let moving = host.begin_move("ana").await;
    assert_eq!(host.engine.stop_turn(&again.id).unwrap(), 1);
    let next = host.start_going_on(&group_chat_of("ana"), "ana", "claude-limit-2");
    let ended = tokio::time::timeout(ROUND, next).await;
    ended.expect("it is cancelled").unwrap();
    drop(moving);
    assert_eq!(host.turn(&again.id).state, TurnState::Stopped);
    release(&mut ben_ends);
    host.quiet().await;
}

#[tokio::test]
async fn a_turn_whose_end_was_missed_ends_with_the_next_one() {
    let host = host(&["ana", "ben"], None);
    host.let_ask("ana", &["ben"]);
    let (turns, _ends) = holds(1);
    host.agent("ana", turns);
    host.agent("ben", vec![]);
    host.own_turn("ana");
    host.wait("ana's own turn", || {
        host.engine.sink.running_turn(&chat_of("ana")).is_some()
    })
    .await;
    let asked = host.asked("ana", "ben");
    let sink = &host.engine.sink;
    sink.note_prompt_accepted(&chat_of("ana"), Some("later"), TurnOrigin::User);
    host.engine.wake();
    let parent = host.ended(asked.from_turn_id.as_ref().unwrap()).await;
    assert_eq!(parent.state, TurnState::Failed);
}

#[tokio::test]
async fn a_draft_edited_during_a_move_does_not_stop_the_hand_offs() {
    let host = host(&["ana", "ben"], Some("ana"));
    let (turns, _ana_ends) = holds(1);
    host.agent("ana", turns);
    let (turns, _ben_ends) = holds(1);
    host.agent("ben", turns);
    let asker = host.send("Go", &[]).remove(0);
    host.runs(&asker).await;
    let asked = host.asked("ana", "ben");
    host.runs(&asked).await;
    let _moving = host.begin_move("ana").await;
    let sink = &host.engine.sink;
    let edited = Some("crew-edit-perm-1");
    sink.note_prompt_accepted(&group_chat_of("ana"), edited, TurnOrigin::User);
    let ended = host.ended(&asker.id).await;
    assert_eq!(ended.state, TurnState::Failed);
    assert_eq!(ended.reason.as_deref(), Some("account_move_failed"));
    assert_eq!(host.turn(&asked.id).state, TurnState::Running);
}

/// Ben's hand-off has ended, and a sub-agent of his woke him since.
#[tokio::test]
async fn a_stop_reaches_what_goes_on_after_a_turn_ended() {
    let host = host(&["ana", "ben"], Some("ana"));
    let (turns, _ana_ends) = holds(2);
    host.agent("ana", turns);
    let (turns, mut ben_ends) = holds(4);
    host.agent("ben", turns);
    let chats_free = || host.is_free("ana") && host.is_free("ben");
    for whole_request in [false, true] {
        let asker = host.send("Go", &[]).remove(0);
        host.runs(&asker).await;
        let asked = host.asked("ana", "ben");
        host.runs(&asked).await;
        release(&mut ben_ends);
        host.ended(&asked.id).await;
        host.goes_on("ben", &format!("subagent-wake-{whole_request}"))
            .await;

        let stopped = if whole_request {
            host.engine.stop_request(&asker.request_id)
        } else {
            host.engine.stop_turn(&asker.id)
        };
        assert_eq!(stopped.unwrap(), 1, "only the asker's turn was open");
        assert_eq!(host.hand_off_error("ben", "ana", TITLE, "Hi"), "no_turn");
        host.wait("both chats", chats_free).await;
        // Its turn was cancelled, not released.
        ben_ends.pop_front();
        host.quiet().await;
    }
    assert_eq!(host.because(Cause::Handoff).len(), 2);
    assert!(host.because(Cause::Replies).is_empty());
}

/// Ben's turn is over and could not be saved as such when a sub-agent of his
/// wakes him.
#[tokio::test]
async fn a_wake_is_stopped_also_while_the_turn_before_it_is_not_saved() {
    for in_the_chat in [false, true] {
        let host = host(&["ana", "ben", "cleo"], Some("ana"));
        let (turns, _ana_ends) = holds(1);
        host.agent("ana", turns);
        let (turns, mut ben_ends) = holds(2);
        host.agent("ben", turns);
        let cleo = host.agent("cleo", vec![]);
        let asker = host.send("Go", &[]).remove(0);
        host.runs(&asker).await;
        let asked = host.asked("ana", "ben");
        host.runs(&asked).await;
        let disk = fill_disk(host.dir.path());
        release(&mut ben_ends);
        let unsaved = || !host.engine.unsaved.lock().is_empty();
        host.wait("the end that is not saved", unsaved).await;
        host.goes_on("ben", "subagent-wake-1").await;
        let to_cleo = host.asked("ben", "cleo");
        assert_eq!(host.turn(&asked.id).state, TurnState::Running);

        if in_the_chat {
            let chat = SessionId(group_chat_of("ben"));
            let cancelled = host.acp.cancel_prompt(&agent_of("ben"), chat).await;
            cancelled.unwrap();
        } else {
            assert!(host.engine.stop_turn(&asker.id).is_err());
        }
        host.wait("ben's chat", || host.is_free("ben")).await;
        free_disk(&disk);
        host.engine.wake();
        host.ended(&asked.id).await;
        assert_eq!(host.ended(&to_cleo.id).await.state, TurnState::Stopped);
        assert!(cleo.lock().is_empty());
    }
}

#[tokio::test]
async fn only_wakes_and_moves_go_on_with_earlier_work() {
    let host = host(&["ana"], None);
    let (sink, chat) = (&host.engine.sink, chat_of("ana"));
    let root_of = |turn: &str, origin| {
        sink.note_prompt_accepted(&chat, Some(turn), origin);
        sink.running(&chat).unwrap().root
    };
    let first = Some("first".to_string());
    assert_eq!(root_of("first", TurnOrigin::User), first);
    for turn in ["subagent-wake-1", "claude-limit-1", "codex-limit-1"] {
        assert_eq!(root_of(turn, TurnOrigin::Host), first, "{turn}");
    }
    assert_eq!(root_of("antigravity-limit-1", TurnOrigin::Host), first);
    for turn in ["mcp-1", "worker-chat-1", "routine-1", "crew-1"] {
        let own = Some(turn.to_string());
        assert_eq!(root_of(turn, TurnOrigin::Host), own, "{turn}");
    }
}
