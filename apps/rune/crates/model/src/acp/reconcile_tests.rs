//! What the recorder's vectors cannot reach: the resend ladder's timers, a
//! reconnect holding it, a resend still on the wire at Stop, and an echo or
//! a turn end that lands before the lost reply.

use serde_json::{Value, json};

use super::prompt::{DispatchOutcome, PromptSettled};
use super::transcript::UserPromptEvent;
use super::types::SessionStatus;
use super::{Effect, Env, Event, State, step};
use crate::Ids;

struct Counter(u64);

impl Ids for Counter {
    fn next_id(&mut self) -> String {
        self.0 += 1;
        format!("id-{}", self.0)
    }
}

struct Chat {
    state: State,
    ids: Counter,
    now: f64,
}

impl Chat {
    /// Session `s1` on the connected `agent-1`, idle.
    fn new() -> Self {
        let state = serde_json::from_value(json!({
            "sessions": { "s1": {
                "id": "s1", "agentId": "agent-1", "cwd": "/work", "status": "active",
                "title": null, "activeTurn": false, "openTurnId": null, "createdAt": 1
            } },
            "messages": { "s1": [] }, "toolCalls": {}, "plans": {}, "commands": {},
            "commandsSeq": {}, "sessionUsage": {}, "sessionIndex": [{ "id": "s1" }],
            "pendingPermissions": {}, "pendingQuestions": {}, "pendingElicitations": {},
            "pendingBrowserConsents": {}, "agentStatus": { "agent-1": "connected" },
            "turnEndNotices": {}, "promptQueues": {}, "suppressQueueFlush": {},
            "agentOptionsCache": {}, "configToLiveAgent": {}, "activeSessionId": "s1",
            "preparedSessions": {}, "agentSwitches": {}, "agents": {}, "pendingSignIn": {},
            "autoOpenBrowserUrl": {}, "launchingSessionIds": {}, "discoveredSessions": {},
            "book": { "seq": 0, "historyWatermarks": {} }
        }))
        .expect("a state");
        Self {
            state,
            ids: Counter(0),
            now: 1_000.0,
        }
    }

    fn apply(&mut self, event: Event) -> Vec<Effect> {
        let mut env = Env {
            now: self.now,
            ids: &mut self.ids,
            server_history: false,
        };
        step(&mut self.state, event, &mut env)
    }

    fn settle(&mut self, outcome: DispatchOutcome) -> Vec<Effect> {
        self.apply(Event::PromptSettled(PromptSettled {
            session_id: "s1".into(),
            turn_id: "id-1".into(),
            outcome,
        }))
    }

    /// Send a prompt whose reply is lost; the ladder's first timer.
    fn send_lost(&mut self) -> Vec<Effect> {
        self.apply(Event::SendPrompt("s1".into(), "hello".into()));
        self.settle(lost())
    }

    fn published(&self) -> Option<Value> {
        self.state.prompt_command_states.get("s1").cloned()
    }
}

fn lost() -> DispatchOutcome {
    DispatchOutcome::Uncertain {
        message: "connection lost".into(),
        outcome_unknown: false,
    }
}

fn unknown() -> DispatchOutcome {
    DispatchOutcome::Uncertain {
        message: "Outcome unknown".into(),
        outcome_unknown: true,
    }
}

/// The ladder's timer among `effects`: its delay and generation.
fn timer(effects: &[Effect]) -> Option<(f64, u64)> {
    effects.iter().find_map(|effect| match effect {
        Effect::PromptResendAfter {
            delay_ms,
            generation,
            ..
        } => Some((*delay_ms, *generation)),
        _ => None,
    })
}

fn resent(effects: &[Effect]) -> bool {
    effects
        .iter()
        .any(|effect| matches!(effect, Effect::DispatchPrompt { turn_id, .. } if turn_id == "id-1"))
}

fn cancels(effects: &[Effect]) -> usize {
    effects
        .iter()
        .filter(|effect| matches!(effect, Effect::CancelPrompt { .. }))
        .count()
}

fn due(chat: &mut Chat, generation: u64) -> Vec<Effect> {
    chat.apply(Event::PromptResendDue("s1".into(), generation))
}

#[test]
fn the_ladder_resends_the_same_turn_and_backs_off_to_its_cap() {
    let mut chat = Chat::new();
    let (mut delay, mut generation) = timer(&chat.send_lost()).expect("the first tick");
    let mut delays = vec![delay];
    for attempt in 2..=6 {
        let effects = due(&mut chat, generation);
        assert!(resent(&effects), "tick {attempt} resends id-1");
        assert_eq!(chat.published().unwrap()["attempts"], json!(attempt - 1));
        (delay, generation) = timer(&chat.settle(lost())).expect("the next tick");
        assert_eq!(chat.published().unwrap()["attempts"], json!(attempt));
        assert_eq!(chat.published().unwrap()["checking"], json!(false));
        delays.push(delay);
    }
    assert_eq!(
        delays,
        [2_000.0, 4_000.0, 8_000.0, 15_000.0, 15_000.0, 15_000.0]
    );
}

#[test]
fn a_tick_from_an_earlier_timer_does_nothing() {
    let mut chat = Chat::new();
    let (_, first) = timer(&chat.send_lost()).expect("a tick");
    chat.apply(Event::RecheckPromptCommand("s1".into()));
    let (_, second) = timer(&chat.settle(lost())).expect("a new tick");
    assert_ne!(first, second);
    assert!(due(&mut chat, first).is_empty());
    assert!(resent(&due(&mut chat, second)));
}

#[test]
fn a_reconnect_holds_the_ladder_and_its_recovery_resends() {
    let mut chat = Chat::new();
    let (_, generation) = timer(&chat.send_lost()).expect("a tick");
    chat.apply(Event::TransportReconnecting(true));
    let held = due(&mut chat, generation);
    assert!(!resent(&held));
    assert_eq!(timer(&held).map(|(delay, _)| delay), Some(2_000.0));
    chat.apply(Event::TransportReconnecting(false));
    let recovered = chat.apply(Event::ResendPendingPrompts(None));
    assert!(resent(&recovered));
    // One resend at a time: a second recovery waits for the first.
    assert!(!resent(
        &chat.apply(Event::ResendPendingPrompts(Some("s1".into())))
    ));
}

#[test]
fn an_unknown_outcome_goes_out_again_only_when_the_user_checks() {
    let mut chat = Chat::new();
    chat.apply(Event::SendPrompt("s1".into(), "hello".into()));
    let held = chat.settle(unknown());
    assert_eq!(timer(&held), None);
    assert_eq!(chat.published().unwrap()["outcomeUnknown"], json!(true));
    assert!(!resent(&chat.apply(Event::ResendPendingPrompts(None))));
    let checked = chat.apply(Event::RecheckPromptCommand("s1".into()));
    assert!(resent(&checked));
    assert_eq!(chat.published().unwrap()["phase"], json!("pending"));
    assert_eq!(chat.published().unwrap()["checking"], json!(true));
}

#[test]
fn stop_during_a_resend_cancels_again_once_it_settles() {
    let mut chat = Chat::new();
    chat.send_lost();
    assert!(resent(
        &chat.apply(Event::RecheckPromptCommand("s1".into()))
    ));
    let stopped = chat.apply(Event::CancelPrompt("s1".into()));
    assert_eq!(cancels(&stopped), 1);
    assert_eq!(chat.published(), None);
    let settled = chat.settle(DispatchOutcome::Answered(json!({ "receipt": "accepted" })));
    assert_eq!(
        cancels(&settled),
        1,
        "the turn the resend started is cancelled"
    );
    assert!(!resent(
        &chat.apply(Event::RecheckPromptCommand("s1".into()))
    ));
}

#[test]
fn an_echo_before_the_lost_reply_accepts_the_turn() {
    let mut chat = Chat::new();
    chat.apply(Event::SendPrompt("s1".into(), "hello".into()));
    chat.apply(Event::UserPrompt(
        UserPromptEvent {
            session_id: "s1".into(),
            turn_id: Some("id-1".into()),
            content: Some(vec![json!({ "type": "text", "text": "hello" })]),
            knows: None,
            via: None,
        },
        Some(3.0),
    ));
    let settled = chat.settle(lost());
    assert_eq!(timer(&settled), None);
    assert_eq!(chat.published(), None);
    assert!(settled.iter().any(|effect| matches!(
        effect,
        Effect::Log { message, .. } if message.contains("lost its reply after its user_prompt echo")
    )));
}

#[test]
fn a_turn_that_moved_on_before_the_lost_reply_waits_for_nothing() {
    let mut chat = Chat::new();
    chat.apply(Event::SendPrompt("s1".into(), "hello".into()));
    let session = chat.state.sessions.get_mut("s1").unwrap();
    session.open_turn_id = None;
    session.active_turn = false;
    assert!(chat.settle(lost()).is_empty());
    assert_eq!(chat.published(), None);
}

#[test]
fn a_tick_after_the_chat_closed_drops_the_command() {
    let mut chat = Chat::new();
    let (_, generation) = timer(&chat.send_lost()).expect("a tick");
    chat.state.sessions.get_mut("s1").unwrap().status = SessionStatus::Closed;
    assert!(!resent(&due(&mut chat, generation)));
    assert_eq!(chat.published(), None);
}

#[test]
fn a_resend_whose_command_was_confirmed_meanwhile_is_ignored() {
    let mut chat = Chat::new();
    chat.send_lost();
    chat.apply(Event::RecheckPromptCommand("s1".into()));
    chat.apply(Event::UserPrompt(
        UserPromptEvent {
            session_id: "s1".into(),
            turn_id: Some("id-1".into()),
            content: Some(vec![json!({ "type": "text", "text": "hello" })]),
            knows: None,
            via: None,
        },
        Some(3.0),
    ));
    assert_eq!(chat.published(), None);
    assert!(chat.settle(lost()).is_empty());
    assert_eq!(chat.published(), None);
}

#[test]
fn a_check_that_comes_back_unknown_holds_without_a_timer() {
    let mut chat = Chat::new();
    chat.send_lost();
    chat.apply(Event::RecheckPromptCommand("s1".into()));
    let held = chat.settle(unknown());
    assert_eq!(timer(&held), None);
    assert_eq!(chat.published().unwrap()["outcomeUnknown"], json!(true));
}

#[test]
fn a_late_terminator_for_an_abandoned_turn_does_not_end_the_chat_turn() {
    let mut chat = Chat::new();
    chat.send_lost();
    chat.apply(Event::CancelPrompt("s1".into()));
    let late = chat.apply(Event::PromptComplete(
        serde_json::from_value(json!({
            "agentId": "agent-1", "sessionId": "s1", "stopReason": "end_turn", "turnId": "id-1"
        }))
        .expect("an event"),
        None,
    ));
    assert!(
        !late
            .iter()
            .any(|effect| matches!(effect, Effect::EndTurn(_))),
        "the abandoned turn id already ended"
    );
}

#[test]
fn a_lost_reply_for_a_wire_turn_this_client_no_longer_runs_waits_for_nothing() {
    let mut chat = Chat::new();
    chat.apply(Event::SendPrompt("s1".into(), "hello".into()));
    chat.state.book.active_wire_turns.remove("s1");
    assert!(chat.settle(lost()).is_empty());
    assert_eq!(chat.published(), None);
}

/// The turns the Stops among `effects` name.
fn stopped(effects: &[Effect]) -> Vec<Option<&str>> {
    let named = |effect| match effect {
        &Effect::CancelPrompt { ref turn_id, .. } => Some(turn_id.as_deref()),
        _ => None,
    };
    effects.iter().filter_map(named).collect()
}

fn theirs(turn: &str) -> Event {
    let event = json!({ "_onUserPrompt": [{ "agentId": "agent-1", "sessionId": "s1", "turnId": turn, "content": [{ "type": "text", "text": turn }] }, null] });
    serde_json::from_value(event).expect("an event")
}

/// It can reach the host late, when another turn runs.
#[test]
fn stop_names_the_turn_on_screen() {
    let mut chat = Chat::new();
    chat.apply(Event::SendPrompt("s1".into(), "hello".into()));
    let own = chat.apply(Event::CancelPrompt("s1".into()));
    assert_eq!(stopped(&own), [Some("id-1")]);

    let mut chat = Chat::new();
    chat.apply(theirs("theirs"));
    let other = chat.apply(Event::CancelPrompt("s1".into()));
    assert_eq!(stopped(&other), [Some("theirs")]);
}

#[test]
fn stop_names_no_turn_when_it_cannot_tell_which_one_is_meant() {
    let mut chat = Chat::new();
    chat.apply(Event::SendPrompt("s1".into(), "hello".into()));
    chat.apply(theirs("theirs"));
    let both = chat.apply(Event::CancelPrompt("s1".into()));
    assert_eq!(stopped(&both), [None], "one runs, and one is on its way");

    let mut chat = Chat::new();
    let session = chat.state.sessions.get_mut("s1").expect("a chat");
    session.agent_working = Some(true);
    let work = chat.apply(Event::CancelPrompt("s1".into()));
    assert_eq!(stopped(&work), [None], "the agent works outside a turn");
}

#[test]
fn a_stop_of_an_unconfirmed_prompt_names_it_both_times() {
    let mut chat = Chat::new();
    chat.send_lost();
    chat.apply(Event::RecheckPromptCommand("s1".into()));
    let first = chat.apply(Event::CancelPrompt("s1".into()));
    assert_eq!(stopped(&first), [Some("id-1")]);
    let again = chat.settle(DispatchOutcome::Answered(json!({ "receipt": "accepted" })));
    assert_eq!(stopped(&again), [Some("id-1")]);
}

/// The turn that the user's next Stop names.
fn press(chat: &mut Chat) -> Option<String> {
    let effects = chat.apply(Event::CancelPrompt("s1".into()));
    let [turn] = stopped(&effects)[..] else { panic!("one Stop: {effects:?}") };
    turn.map(str::to_owned)
}

fn answered(chat: &mut Chat, turn: &str) {
    chat.apply(Event::StopAnswered("s1".into(), turn.into()));
}

/// The host can run another turn than this client thinks: a Stop by name then does nothing.
#[test]
fn a_second_stop_of_the_same_turn_ends_whatever_runs() {
    for own in [true, false] {
        let mut chat = Chat::new();
        chat.apply(if own { Event::SendPrompt("s1".into(), "hello".into()) } else { theirs("theirs") });
        let turn = if own { "id-1" } else { "theirs" };
        assert_eq!(press(&mut chat).as_deref(), Some(turn));
        answered(&mut chat, turn);
        assert_eq!(press(&mut chat), None);
        assert_eq!(press(&mut chat), None, "and each one after it");
    }
}

#[test]
fn a_stop_without_an_answer_counts_after_a_second() {
    let mut chat = Chat::new();
    chat.apply(theirs("theirs"));
    assert_eq!(press(&mut chat).as_deref(), Some("theirs"));
    chat.now += 999.0;
    assert_eq!(press(&mut chat).as_deref(), Some("theirs"), "a double click");
    chat.now += 1.0;
    assert_eq!(press(&mut chat), None, "the time counts from the first press");
}

/// The first press gives an unconfirmed prompt up, so no turn is open any more. A double click still means that one: the
/// host may have started another meanwhile.
#[test]
fn a_double_click_on_an_unconfirmed_prompt_names_it_both_times() {
    let mut chat = Chat::new();
    chat.send_lost();
    assert_eq!(press(&mut chat).as_deref(), Some("id-1"));
    chat.now += 999.0;
    assert_eq!(press(&mut chat).as_deref(), Some("id-1"));
    chat.now += 1.0;
    assert_eq!(press(&mut chat), None);
}

#[test]
fn the_first_stop_of_the_next_turn_names_it() {
    let mut chat = Chat::new();
    chat.apply(theirs("one"));
    press(&mut chat);
    chat.apply(theirs("two"));
    chat.now += 5_000.0;
    assert_eq!(press(&mut chat).as_deref(), Some("two"));
    answered(&mut chat, "one");
    assert_eq!(press(&mut chat).as_deref(), Some("two"), "the late answer was for the turn before");
    answered(&mut chat, "two");
    assert_eq!(press(&mut chat), None);
}
