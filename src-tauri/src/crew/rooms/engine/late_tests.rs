//! What a member does in a group's chat after the turn the group waited for: a
//! new entry in the group, and nothing in the member's own chat.

use super::*;
use crate::crew::rooms::test_install;
use crate::web::permissions::QuestionRendezvous;

const WAKE: &str = "subagent-wake-1";

impl Host {
    /// The entries of late work, oldest first.
    pub(in super::super) fn late(&self) -> Vec<Turn> {
        let turns = self.because(Cause::Message).into_iter();
        turns.filter(|turn| turn.follows.is_some()).collect()
    }

    /// Ana answered the message and her turn is over.
    async fn answered(&self, ends: &mut VecDeque<oneshot::Sender<()>>, answer: &str) -> Turn {
        let turn = self.send("Check the orders", &[]).remove(0);
        self.runs(&turn).await;
        self.say("ana", answer);
        release(ends);
        self.ended(&turn.id).await
    }

    async fn chat_is_free(&self, chat: &str) {
        self.wait("the chat", || !self.engine.sink.is_busy(chat))
            .await;
    }

    /// The agent of `member` begins or ends work in the group's chat without a
    /// turn.
    pub(in super::super) fn agent_works(&self, member: &str, working: bool) {
        let chat = group_chat_of(member);
        events::emit_agent_working(self.acp.sinks(), &agent_of(member), &chat, working);
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_a_sub_agent_brings_after_the_turn_is_a_new_entry_of_the_group() {
    let host = host_with_history(&["ana"], "ana").await;
    let (turns, mut ends) = holds(2);
    let ana = host.agent("ana", turns);
    let turn = host.answered(&mut ends, "My helper looks").await;
    assert_eq!(turn.text.as_deref(), Some("My helper looks"));

    host.goes_on("ana", WAKE).await;
    assert!(host.late().is_empty(), "she said nothing yet");
    host.say("ana", "All orders are fine");
    let late = host.late().remove(0);
    assert_eq!(late.state, TurnState::Running);
    assert_eq!(late.follows.as_ref(), Some(&turn.id));
    assert_eq!(late.request_id, turn.request_id);
    assert_eq!(late.chat_id, Some(group_chat_of("ana")));
    assert!(late.seq > turn.seq, "at the end of the group");
    release(&mut ends);
    let late = host.ended(&late.id).await;
    assert_eq!(late.state, TurnState::Done);
    assert_eq!(late.text.as_deref(), Some("All orders are fine"));

    assert_eq!(host.turn(&turn.id).rev, turn.rev, "the answer stays");
    let history = host.acp.persistence().unwrap();
    assert_eq!(history.last_seq(&chat_of("ana")).unwrap(), 0);
    // Nobody asked for it, so nobody can ask for it again.
    let refused = host.engine.retry(&late.id, None).unwrap_err();
    assert_eq!(refused.code(), "CREW_TURN_STATE");

    // She does not hear her own late words again.
    let next = host.send("Thank you", &[]).remove(0);
    host.ended(&next.id).await;
    assert_eq!(times(&ana, "All orders are fine"), 0);
}

#[tokio::test]
async fn a_member_that_goes_on_without_a_word_leaves_nothing_in_the_group() {
    let host = host(&["ana"], Some("ana"));
    let (turns, mut ends) = holds(2);
    host.agent("ana", turns);
    host.answered(&mut ends, "Done").await;
    host.goes_on("ana", WAKE).await;
    host.say("ana", " \n");
    release(&mut ends);
    host.chat_is_free(&group_chat_of("ana")).await;
    host.quiet().await;
    assert!(host.late().is_empty());
}

/// The question would only be in a chat that no list shows.
#[tokio::test]
async fn a_late_question_shows_in_the_group_and_the_entry_can_be_stopped() {
    let host = host(&["ana"], Some("ana"));
    let _installed = test_install::install(Arc::clone(&host.engine));
    host.relay
        .set_question_rendezvous(Arc::new(QuestionRendezvous::new(Arc::clone(&host.acp))));
    let (turns, mut ends) = holds(2);
    host.agent("ana", turns);
    let turn = host.answered(&mut ends, "My helper looks").await;
    host.goes_on("ana", WAKE).await;
    host.raise_question("q-1");
    let late = host.late().remove(0);
    assert_eq!(host.waits_on(&late.id), Some(json!("q-1")));
    assert_eq!(host.waits_on(&turn.id), None);
    // An approval shows at the same entry.
    let shown = crate::crew::rooms::shown_in(&group_chat_of("ana"));
    assert_eq!(shown.as_ref(), Some(&late.id));
    assert_eq!(host.late().len(), 1);

    assert_eq!(host.engine.stop_turn(&late.id).unwrap(), 1);
    assert_eq!(host.ended(&late.id).await.state, TurnState::Stopped);
    host.chat_is_free(&group_chat_of("ana")).await;
}

/// The user corrects a draft after the turn that made it, or asks the member to
/// look again at what was strange in it. The group gets the answer.
#[tokio::test]
async fn an_edited_draft_and_a_check_of_an_ended_turn_go_on_below_it() {
    for goes_on in ["crew-edit-late-draft", "crew-edit-late-draft~5"] {
        goes_on_below_its_turn(goes_on).await;
    }
}

async fn goes_on_below_its_turn(goes_on: &str) {
    let host = host(&["ana"], Some("ana"));
    let _installed = test_install::install(Arc::clone(&host.engine));
    let (turns, mut ends) = holds(2);
    host.agent("ana", turns);
    let turn = host.answered(&mut ends, "Here is a draft").await;
    let request = json!({
        "requestId": "late-draft", "agentId": "ana-agent", "sessionId": group_chat_of("ana"),
        "turnId": chat_turn_id(&turn.id), "memberId": "ana", "createdAt": 1,
        "toolCallId": "call", "title": "Send", "options": [], "preview": "", "state": "pending"
    });
    let request = serde_json::from_value(request).unwrap();
    host.crew.requests.insert(request).unwrap();
    host.goes_on("ana", goes_on).await;
    host.say("ana", "Sent it");
    let late = host.late().remove(0);
    assert_eq!(late.follows.as_ref(), Some(&turn.id));
    release(&mut ends);
    assert_eq!(host.ended(&late.id).await.state, TurnState::Done);
}

/// The group stops waiting after two hours, and still gets the answer.
#[tokio::test(start_paused = true)]
async fn an_answer_that_takes_too_long_comes_as_an_entry_of_its_own() {
    let host = host(&["ana"], Some("ana"));
    let (turns, mut ends) = holds(1);
    host.agent("ana", turns);
    let turn = host.send("Check every order", &[]).remove(0);
    host.runs(&turn).await;
    tokio::time::sleep(MAX_RUN + ROUND).await;
    let given_up = host.turn(&turn.id);
    assert_eq!(given_up.state, TurnState::Failed);
    assert_eq!(given_up.reason.as_deref(), Some("still_working"));
    assert!(host.late().is_empty());

    host.say("ana", "Four are missing");
    let late = host.late().remove(0);
    assert_eq!(late.follows.as_ref(), Some(&turn.id));
    release(&mut ends);
    assert_eq!(host.ended(&late.id).await.state, TurnState::Done);
}

/// The agent writes on behind its answer, without a turn that the host began.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_an_agent_adds_by_itself_is_posted_without_the_answer_before_it() {
    let host = host_with_history(&["ana"], "ana").await;
    let (turns, mut ends) = holds(1);
    host.agent("ana", turns);
    let turn = host.answered(&mut ends, "The build runs.").await;

    host.agent_works("ana", true);
    host.say("ana", " It is green.");
    assert!(host.late().is_empty(), "it may still be the same answer");
    host.agent_works("ana", false);
    host.wait("the entry", || !host.late().is_empty()).await;
    let late = host.ended(&host.late()[0].id).await;
    assert_eq!(late.text.as_deref(), Some("It is green."));
    assert_eq!(late.follows.as_ref(), Some(&turn.id));

    // It worked again and had nothing to say.
    host.agent_works("ana", true);
    host.agent_works("ana", false);
    host.quiet().await;
    assert_eq!(host.late().len(), 1);
}

/// The chat takes one turn at a time, and the late work is said first.
#[tokio::test]
async fn a_message_that_comes_during_late_work_waits_for_it() {
    let host = host(&["ana"], Some("ana"));
    let (turns, mut ends) = holds(2);
    let ana = host.agent("ana", turns);
    host.answered(&mut ends, "My helper looks").await;
    host.goes_on("ana", WAKE).await;
    let next = host.send("And the stock", &[]).remove(0);
    host.until(&next.id, |turn| turn.waiting == Some(Waiting::Busy))
        .await;
    assert_eq!(times(&ana, "And the stock"), 0);
    release(&mut ends);
    assert_eq!(host.ended(&next.id).await.state, TurnState::Done);
}

/// The agent of a chat that is over still talks until it is stopped, also when
/// the group came back under its id meanwhile.
#[tokio::test]
async fn a_chat_that_is_over_shows_no_late_words() {
    for is_made_anew in [false, true] {
        let host = host(&["ana", "ben"], Some("ana"));
        let (turns, mut ends) = holds(2);
        host.agent("ana", turns);
        host.answered(&mut ends, "My helper looks").await;
        host.goes_on("ana", WAKE).await;
        if is_made_anew {
            host.crew.delete_group(GROUP).unwrap();
            host.crew
                .upsert_group(group(&["ana", "ben"], Some("ana")))
                .unwrap();
        } else {
            host.crew
                .upsert_group(group(&["ben"], Some("ben")))
                .unwrap();
        }
        let chat = group_chat_of("ana");
        host.say_in(&chat, "ana", "Half of it is done");
        assert!(host.late().is_empty(), "made anew: {is_made_anew}");
        // It may be stopped before that.
        let _ = ends.pop_front().unwrap().send(());
        host.chat_is_free(&chat).await;
        host.quiet().await;
        assert!(host.late().is_empty(), "made anew: {is_made_anew}");
    }
}

/// Nobody can read or answer it once she is out of the group.
#[tokio::test]
async fn late_work_stops_when_its_member_leaves_the_group() {
    let host = host(&["ana", "ben"], Some("ana"));
    let (turns, mut ends) = holds(2);
    host.agent("ana", turns);
    host.answered(&mut ends, "My helper looks").await;
    host.goes_on("ana", WAKE).await;
    host.say("ana", "Half of it is done");
    let late = host.late().remove(0);
    host.crew
        .upsert_group(group(&["ben"], Some("ben")))
        .unwrap();
    let late = host.ended(&late.id).await;
    assert_eq!((late.state, late.reason), (TurnState::Stopped, None));
    host.chat_is_free(&group_chat_of("ana")).await;
}
