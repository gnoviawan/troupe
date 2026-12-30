//! A job whose AI reached its limit: what it waits for, and what the person
//! hears of it.

use super::*;
use crate::acp::codex_limit::{self, CodexLimitHandle};
use crate::crew::another_ai::GoOn;
use crate::crew::rooms::works::TurnEnd;
use crate::web::sink::AcpEvent;

fn waits_until(at: u64) -> impl Fn(&Work) -> bool {
    move |job| job.waits_for_limit() && job.next_at == Some(at)
}

/// Some agents end the turn at the limit, and others hold it open.
#[tokio::test]
async fn a_limit_with_a_known_time_is_waited_for_and_the_round_goes_on() {
    for is_held_open in [false, true] {
        let (mut turns, mut ends) = holds(1);
        if is_held_open {
            let (turn, end, _) = hold();
            turns.push(turn);
            ends.push_back(end);
        } else {
            turns.push(FakeTurn::AtLimit);
        }
        let (turn, end, _) = hold();
        turns.push(turn);
        ends.push_back(end);
        let mut room = Room::new(turns, ends).await;
        let (host, chat) = (&room.host, chat_of("ana"));
        host.begins_job("ana", &mut room.ends).await;
        if is_held_open {
            room.host.in_round("ana", 1).await;
        } else {
            let reached = || room.ana.lock().len() == 2 && host.engine.sink.has_unheard(&chat);
            host.wait("the limit", reached).await;
        }

        let at = now_ms() + 60 * 1000;
        room.resumes_at(at);
        room.until("the wait", waits_until(at)).await;
        room.resumes_at(at + 1000);
        room.until("the new time", waits_until(at + 1000)).await;
        assert_eq!(room.ana.lock().len(), 2, "no round of its own");
        assert!(room.pushes.kinds().is_empty());

        let session = SessionId(chat.clone());
        let moving = room.host.acp.begin_host_move(&session).await;
        if is_held_open {
            let agent = agent_of("ana");
            room.host.acp.cancel_prompt(&agent, session).await.unwrap();
            let cut_off = || room.host.engine.sink.running_turn(&chat).is_none();
            room.host.wait("the cut", cut_off).await;
            // It was cut off, not released.
            drop(room.ends.pop_front());
        }
        room.host.goes_on_in(&chat, "ana", "claude-limit-1").await;
        drop(moving);
        room.until("the round", is_in(CrewWorkPhase::Round)).await;
        let job = room.ends_well().await;
        assert_eq!((job.rounds, job.round_turns.len()), (1, 1));
        assert_eq!(room.pushes.kinds(), [Kind::TurnFinished]);
    }
}

/// The chat does not go on by itself any more then, so the job does.
#[tokio::test]
async fn a_limit_with_a_known_time_is_waited_for_over_a_restart() {
    let room = Room::begun(1).await;
    room.host.in_round("ana", 1).await;
    room.uses("Send the mail", "execute");
    let at = now_ms() + 2000;
    room.resumes_at(at);
    room.until("the wait", waits_until(at)).await;

    let mut room = room.restarted(1).await;
    assert!(waits_until(at)(&room.job()));
    room.host.in_round("ana", 2).await;
    assert!(now_ms() >= at);
    assert_eq!(room.ana.lock().len(), 1);
    room.ends_well().await;
    assert_eq!(room.pushes.kinds(), [Kind::TurnFinished]);
}

#[tokio::test]
async fn a_limit_nobody_knows_the_end_of_asks_and_the_job_goes_on_with_its_chat() {
    let mut room = Room::at_limit().await;
    let job = room.halts(CrewWorkWhy::AiLimit).await;
    assert_eq!(job.answers(), [CrewWorkAnswer::GoOn, CrewWorkAnswer::Stop]);
    room.host
        .wait("the push", || !room.pushes.kinds().is_empty())
        .await;
    assert_eq!(room.pushes.kinds(), [Kind::QuestionWaiting]);
    assert_eq!(room.ana.lock().len(), 2, "it does not try again by itself");
    let [shown, hidden] = room.pushes.says(&room.host, 0);
    assert!(shown.contains("The AI's limit is reached."), "{shown}");
    assert_eq!(hidden, "Member ana needs you.");

    let chat = chat_of("ana");
    room.host.goes_on_in(&chat, "ana", "claude-limit-1").await;
    room.until("the round", is_in(CrewWorkPhase::Round)).await;
    let job = room.ends_well().await;
    assert_eq!(job.rounds, 1);
    // The same turn halted the job and ended it, and both are heard.
    let pushes = Arc::clone(&room.pushes);
    let both = || pushes.kinds().len() == 2;
    room.host.wait("the push of the end", both).await;
    assert_eq!(pushes.kinds(), [Kind::QuestionWaiting, Kind::TurnFinished]);
    let shown = pushes.on_a_phone().await;
    assert_eq!(shown.len(), 2);
    assert_ne!(shown[0], shown[1], "a phone replaces one of the same id");
}

/// Longer than a job waits when nothing of the host works on its limit.
const TOO_LONG: Duration = Duration::from_millis(800);

/// The host reads the accounts for that, which can take a while.
#[tokio::test]
async fn nothing_is_told_while_the_host_decides_what_follows_a_limit() {
    for decides in [true, false] {
        let room = Room::at_limit().await;
        let (limits, inbox) = CodexLimitHandle::channel();
        limits.sink().emit(&AcpEvent {
            sid: Some(chat_of("ana")),
            type_: events::EVENT_AGENT_ERROR,
            payload: json!({
                "agentId": "ana-agent", "sessionId": chat_of("ana"),
                "data": { "errorKind": "rate_limited" }
            }),
        });
        room.host.acp.set_codex_limit(limits);
        tokio::time::sleep(TOO_LONG).await;
        assert!(room.pushes.kinds().is_empty());
        assert_eq!(room.job().state, CrewWorkState::Working);

        // It leaves the chat as it is, or never comes back to it.
        let _stuck = (!decides).then_some(inbox);
        room.halts(CrewWorkWhy::AiLimit).await;
        let told = || room.pushes.kinds() == [Kind::QuestionWaiting];
        room.host.wait("the push", told).await;
    }
}

#[tokio::test]
async fn nothing_is_told_while_the_chat_moves_after_a_limit() {
    let mut room = Room::at_limit().await;
    let chat = chat_of("ana");
    let moving = room
        .host
        .acp
        .begin_host_move(&SessionId(chat.clone()))
        .await;
    tokio::time::sleep(TOO_LONG).await;
    assert!(room.pushes.kinds().is_empty());
    assert_eq!(room.job().state, CrewWorkState::Working);

    room.host.goes_on_in(&chat, "ana", "claude-limit-1").await;
    drop(moving);
    room.until("the round", is_in(CrewWorkPhase::Round)).await;
    let job = room.ends_well().await;
    assert_eq!(job.rounds, 1);
    assert_eq!(room.pushes.kinds(), [Kind::TurnFinished]);
}

/// Who does not want the chat to go on does not want a round of the job either.
#[tokio::test]
async fn a_job_asks_once_the_person_cancels_that_the_chat_goes_on() {
    let room = Room::at_limit().await;
    let at = now_ms() + 60 * 1000;
    room.resumes_at(at);
    room.until("the wait", waits_until(at)).await;

    let (limits, inbox) = CodexLimitHandle::channel();
    let (acp, relay) = (&room.host.acp, &room.host.relay);
    let runtime = tokio::runtime::Handle::current();
    codex_limit::start(acp, relay, limits.clone(), inbox, &runtime);
    room.limit_action(&json!({ "action": "resume_cancelled" }));
    let chat = SessionId(chat_of("ana"));
    limits.set_resume(chat, None).await.unwrap();
    let job = room.halts(CrewWorkWhy::AiLimit).await;
    assert_eq!(job.answers(), [CrewWorkAnswer::GoOn, CrewWorkAnswer::Stop]);
    let told = || room.pushes.kinds() == [Kind::QuestionWaiting];
    room.host.wait("the push", told).await;
}

/// The limit was of the AI that the member had before.
#[tokio::test]
async fn a_member_with_another_ai_does_not_wait_for_the_limit_of_the_old_one() {
    let host = host(&["ana"], Some("ana"));
    let (turns, mut ends) = holds(2);
    let (old, new) = (group_chat_of("ana"), "ana-on-another-ai");
    let chats = vec![chat_of("ana"), old.clone(), new.to_string()];
    let acp = &host.acp;
    acp.install_scripted_agent_with_chats(agent_of("ana"), chats, turns);
    let first = host.send("All three, please", &[]).remove(0);
    host.runs(&first).await;
    host.set_paused("ana", true);
    host.reports(&old, by_words(), 1, Wish::GoOn);
    release(&mut ends);
    let heard = |job: &Work| job.ended_turn.is_some();
    let job = host.until_job("ana", "the end of the answer", heard).await;
    let at = now_ms() + 60 * 60 * 1000;
    let limit = TurnEnd::AiLimit { until: Some(at) };
    host.engine.work_hears(&job.id, limit).unwrap();
    assert!(waits_until(at)(&host.job("ana")));

    host.crew.chat_in_group("ana", GROUP, new);
    host.set_paused("ana", false);
    host.in_round("ana", 1).await;
}

/// The person picked another AI in the member's own chat. A job that knew no
/// end of the limit goes on there too, and neither begins anew. After a new topic
/// the AI is the same, so one that waits for the limit keeps its time, and one
/// that stands still goes on only from its card.
#[tokio::test]
async fn a_job_in_the_members_own_chat_moves_to_the_chat_that_takes_over() {
    let in_an_hour = now_ms() + 60 * 60 * 1000;
    let cases = [Some(in_an_hour), None].map(|until| [(until, false), (until, true)]);
    for (until, new_topic) in cases.into_iter().flatten() {
        let host = host(&["ana"], Some("ana"));
        let (turns, mut ends) = holds(2);
        let (old, new) = (chat_of("ana"), "ana-on-another-ai");
        let chats = vec![old.clone(), new.to_string()];
        let acp = &host.acp;
        acp.install_scripted_agent_with_chats(agent_of("ana"), chats, turns);
        let first = host.writes("ana").await;
        host.reports(&old, by_words(), 1, Wish::GoOn);
        host.set_paused("ana", true);
        release(&mut ends);
        assert!(first.await.unwrap());
        let heard = |job: &Work| job.ended_turn.is_some();
        let job = host.until_job("ana", "the end of the answer", heard).await;
        let limit = TurnEnd::AiLimit { until };
        host.engine.work_hears(&job.id, limit).unwrap();
        let job_at_limit = host.job("ana");
        assert_eq!(job_at_limit.why, Some(CrewWorkWhy::AiLimit));

        let member = host.crew.state().member("ana").cloned().unwrap();
        let picked = GoOn {
            agent: "another-ai",
            instead_of: &old,
            may_approve: true,
            new_topic,
        };
        // The person cannot begin a topic while a job waits by itself.
        let _installed = test_install::install(Arc::clone(&host.engine));
        assert_eq!(has_job_that_goes_on(&old), until.is_some());
        let goes_on = host.crew.goes_on_in(&member, &picked, new, true);
        goes_on.unwrap();
        host.set_paused("ana", false);
        if new_topic {
            let moved = |job: &Work| job.chat_id == new;
            host.until_job("ana", "the new chat", moved).await;
            assert!(host.engine.end_works_left());
            let now = host.job("ana");
            let before = (job_at_limit.state, until, job_at_limit.rounds);
            assert_eq!((now.state, now.next_at, now.rounds), before);
            if until.is_some() {
                continue;
            }
            host.press(&now, CrewWorkAnswer::GoOn);
        }
        host.in_round("ana", 1).await;
        let now = host.job("ana");
        assert_eq!((now.id, now.chat_id.as_str()), (job.id, new));
    }
}
