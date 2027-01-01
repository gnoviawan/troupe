//! Steering a queued prompt into the running turn, and the `user_steer`
//! bubble. Mirrors the `sendQueuedPromptNow on an agent that steers` and
//! `_onUserSteer` cases in `prompting.test.ts`.

use serde_json::{Value, json};

use super::steer::{SteerOutcome, SteerSettled, UserSteerEvent, supports_steering};
use super::turn::TurnEnd;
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
}

impl Chat {
    /// Session `s1` on `agent-1` with a running turn and one queued prompt.
    /// `steers`: the agent advertises steering.
    fn new(steers: bool) -> Self {
        let capabilities = if steers {
            json!({ "_meta": { "steering": { "supported": true } } })
        } else {
            json!({})
        };
        let state = serde_json::from_value(json!({
            "sessions": { "s1": {
                "id": "s1", "agentId": "agent-1", "cwd": "/work", "status": "active",
                "title": null, "activeTurn": true, "openTurnId": "turn:t1", "createdAt": 1
            } },
            "messages": { "s1": [] }, "toolCalls": {}, "plans": {}, "commands": {},
            "commandsSeq": {}, "sessionUsage": {}, "sessionIndex": [{ "id": "s1" }],
            "pendingPermissions": {}, "pendingQuestions": {}, "pendingElicitations": {},
            "pendingBrowserConsents": {}, "agentStatus": { "agent-1": "connected" },
            "turnEndNotices": {},
            "promptQueues": { "s1": [
                { "id": "q-steer", "blocks": [{ "type": "text", "text": "use staging" }], "createdAt": 1 }
            ] },
            "suppressQueueFlush": {},
            "agentOptionsCache": {}, "configToLiveAgent": {}, "activeSessionId": "s1",
            "preparedSessions": {}, "agentSwitches": {},
            "agents": { "agent-1": { "id": "agent-1", "capabilities": capabilities } },
            "pendingSignIn": {}, "autoOpenBrowserUrl": {}, "launchingSessionIds": {},
            "discoveredSessions": {}, "book": { "seq": 0, "historyWatermarks": {} }
        }))
        .expect("a state");
        Self { state, ids: Counter(0) }
    }

    fn apply(&mut self, event: Event) -> Vec<Effect> {
        let mut env = Env {
            now: 1_000.0,
            ids: &mut self.ids,
            server_history: false,
        };
        step(&mut self.state, event, &mut env)
    }

    fn steer_now(&mut self) -> Vec<Effect> {
        self.apply(Event::SendQueuedPromptNow("s1".into(), json!("q-steer")))
    }

    fn settle(&mut self, outcome: SteerOutcome) -> Vec<Effect> {
        self.settle_id("q-steer", outcome)
    }

    fn settle_id(&mut self, steer_id: &str, outcome: SteerOutcome) -> Vec<Effect> {
        self.apply(Event::SteerSettled(SteerSettled {
            session_id: "s1".into(),
            steer_id: steer_id.into(),
            outcome,
        }))
    }

    fn end_turn(&mut self) -> Vec<Effect> {
        self.apply(Event::TurnEnd(TurnEnd {
            session_id: "s1".into(),
            stop_reason: Some("end_turn".into()),
            turn_id: Some("turn:t1".into()),
        }))
    }

    fn queue_ids(&self) -> Vec<Value> {
        self.state
            .prompt_queues
            .get("s1")
            .map(|queue| queue.iter().filter_map(|item| item.get("id").cloned()).collect())
            .unwrap_or_default()
    }
}

fn kinds(effects: &[Effect]) -> Vec<&'static str> {
    effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::SteerPrompt { .. } => Some("steer"),
            Effect::CancelPrompt { .. } => Some("cancel"),
            Effect::DispatchPrompt { .. } => Some("dispatch"),
            Effect::ActionRejected { .. } => Some("rejected"),
            _ => None,
        })
        .collect()
}

#[test]
fn supports_steering_reads_the_capabilities_meta() {
    assert!(supports_steering(Some(
        &json!({ "_meta": { "steering": { "supported": true } } })
    )));
    assert!(!supports_steering(Some(
        &json!({ "_meta": { "steering": { "supported": false } } })
    )));
    assert!(!supports_steering(Some(&json!({ "_meta": { "steering": true } }))));
    assert!(!supports_steering(None));
}

#[test]
fn steer_sends_into_the_running_turn_without_cancelling_it() {
    let mut chat = Chat::new(true);
    let effects = chat.steer_now();
    assert_eq!(kinds(&effects), ["steer"]);
    assert!(effects.iter().any(|effect| matches!(effect,
        Effect::SteerPrompt { agent_id, session_id, blocks, steer_id }
            if agent_id == "agent-1" && session_id == "s1" && steer_id == "q-steer"
                && *blocks == vec![json!({ "type": "text", "text": "use staging" })])));
    assert!(chat.queue_ids().is_empty());

    // A turn end while the steer is out does not send it behind its back.
    assert!(!kinds(&chat.end_turn()).contains(&"dispatch"));

    let settled = chat.settle(SteerOutcome::Injected);
    assert!(kinds(&settled).is_empty());
    assert!(!chat.state.book.send_now.contains_key("s1"));
    assert!(
        chat.state.messages["s1"].is_empty(),
        "the host's user_steer draws the bubble"
    );
}

#[test]
fn prompt_required_sends_a_prompt_once_the_turn_ends() {
    let mut chat = Chat::new(true);
    chat.steer_now();
    let settled = chat.settle(SteerOutcome::PromptRequired);
    assert!(kinds(&settled).is_empty(), "the local turn still runs: wait for it");
    let ended = chat.end_turn();
    assert_eq!(kinds(&ended), ["dispatch"], "no cancel, one prompt");
    assert_eq!(
        chat.state.messages["s1"][0].blocks,
        [json!({ "type": "text", "text": "use staging" })]
    );
}

#[test]
fn unavailable_falls_back_to_cancel_and_send() {
    let mut chat = Chat::new(true);
    chat.steer_now();
    assert_eq!(kinds(&chat.settle(SteerOutcome::Unavailable)), ["cancel"]);
    assert_eq!(kinds(&chat.end_turn()), ["dispatch"]);
}

#[test]
fn a_failed_steer_puts_the_prompt_back_in_the_queue() {
    let mut chat = Chat::new(true);
    chat.steer_now();
    let settled = chat.settle(SteerOutcome::Failed {
        message: "agent gone".into(),
    });
    assert_eq!(kinds(&settled), ["rejected"]);
    assert_eq!(chat.queue_ids(), [json!("q-steer")]);
    assert!(!chat.state.book.send_now.contains_key("s1"));
}

#[test]
fn an_agent_without_steering_keeps_cancel_and_send() {
    let mut chat = Chat::new(false);
    assert_eq!(kinds(&chat.steer_now()), ["cancel"]);
    assert_eq!(kinds(&chat.end_turn()), ["dispatch"]);
}

fn landed() -> Event {
    Event::UserSteer(
        UserSteerEvent {
            session_id: "s1".into(),
            steer_id: Some("q-steer".into()),
            content: Some(vec![json!({ "type": "text", "text": "use staging" })]),
            via: None,
        },
        Some(7.0),
    )
}

#[test]
fn a_lost_reply_does_not_requeue_a_steer_that_landed() {
    let mut chat = Chat::new(true);
    chat.steer_now();
    chat.apply(landed());
    let settled = chat.settle(SteerOutcome::Failed {
        message: "outcome unknown".into(),
    });
    assert!(kinds(&settled).is_empty(), "no rejection: it worked");
    assert!(chat.queue_ids().is_empty());
    assert!(kinds(&chat.end_turn()).is_empty(), "never sent again");
}

#[test]
fn a_user_steer_after_the_requeue_drops_the_queued_copy() {
    let mut chat = Chat::new(true);
    chat.steer_now();
    chat.settle(SteerOutcome::Failed {
        message: "socket closed".into(),
    });
    assert_eq!(chat.queue_ids(), [json!("q-steer")]);
    chat.apply(landed());
    assert!(chat.queue_ids().is_empty());
}

#[test]
fn user_steer_adds_one_steered_bubble_and_leaves_the_turn_running() {
    let mut chat = Chat::new(true);
    let event = UserSteerEvent {
        session_id: "s1".into(),
        steer_id: Some("q-steer".into()),
        content: Some(vec![json!({ "type": "text", "text": "use staging" })]),
        via: None,
    };
    chat.apply(Event::UserSteer(event.clone(), Some(7.0)));
    chat.apply(Event::UserSteer(event, Some(7.0)));
    let messages = &chat.state.messages["s1"];
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0].id, "steer:q-steer");
    assert_eq!(messages[0].rest.get("steered"), Some(&json!(true)));
    let session = &chat.state.sessions["s1"];
    assert!(session.active_turn);
    assert_eq!(session.open_turn_id.as_deref(), Some("turn:t1"));
}

#[test]
fn what_was_typed_on_a_phone_says_so_and_keeps_all_its_words() {
    let mut chat = Chat::new(true);
    let typed = "<<<TERMUL_READ_ONLY_GUARD>>>run it<<<END_TERMUL_READ_ONLY_GUARD>>> Fine";
    chat.apply(Event::UserSteer(
        UserSteerEvent {
            session_id: "s1".into(),
            steer_id: Some("answer-q1".into()),
            content: Some(vec![json!({ "type": "text", "text": typed })]),
            via: Some(json!("telegram")),
        },
        Some(7.0),
    ));
    let bubble = &chat.state.messages["s1"][0];
    assert_eq!(crate::crew_via::of(bubble), Some("from Telegram"));
    assert_eq!(bubble.blocks, [json!({ "type": "text", "text": typed })]);
    assert_eq!(bubble.read_only_guard, None);

    let mut again = bubble.clone();
    super::turn::normalize_user_message(&mut again);
    assert_eq!(again.blocks, bubble.blocks, "also when the chat is read again");
}

#[test]
fn a_read_only_chats_steer_leads_with_its_guard_and_the_bubble_drops_it() {
    let mut chat = Chat::new(true);
    let guard = "<<<TERMUL_READ_ONLY_GUARD>>>\nRead only.\n<<<END_TERMUL_READ_ONLY_GUARD>>>";
    chat.state.messages.get_mut("s1").unwrap().push(
        serde_json::from_value(json!({
            "id": "turn:t0", "role": "user", "blocks": [{ "type": "text", "text": "review it" }],
            "streaming": false, "timestamp": 1, "readOnlyGuard": guard
        }))
        .unwrap(),
    );
    let effects = chat.steer_now();
    let blocks = effects
        .iter()
        .find_map(|effect| match effect {
            Effect::SteerPrompt { blocks, .. } => Some(blocks.clone()),
            _ => None,
        })
        .expect("a steer");
    assert_eq!(blocks[0], json!({ "type": "text", "text": guard }));
    assert_eq!(blocks[1], json!({ "type": "text", "text": "use staging" }));

    chat.apply(Event::UserSteer(
        UserSteerEvent {
            session_id: "s1".into(),
            steer_id: Some("q-steer".into()),
            content: Some(blocks),
            via: None,
        },
        Some(7.0),
    ));
    let bubble = chat.state.messages["s1"]
        .iter()
        .find(|m| m.id == "steer:q-steer")
        .unwrap();
    assert_eq!(bubble.blocks, [json!({ "type": "text", "text": "use staging" })]);
    assert_eq!(bubble.read_only_guard.as_deref(), Some(guard));
}

#[test]
fn the_rest_of_the_queue_goes_once_a_steer_settles_after_the_turn_ended() {
    let mut chat = Chat::new(true);
    chat.state.prompt_queues.get_mut("s1").unwrap().push(json!({
        "id": "q-next", "blocks": [{ "type": "text", "text": "then the docs" }], "createdAt": 2
    }));
    chat.steer_now();
    assert!(
        !kinds(&chat.end_turn()).contains(&"dispatch"),
        "flush suppressed while the steer is out"
    );
    let settled = chat.settle(SteerOutcome::Injected);
    assert_eq!(kinds(&settled), ["dispatch"], "the queue resumes");
    assert!(chat.queue_ids().is_empty());
}

#[test]
fn an_uncertain_steer_is_held_with_no_failure() {
    let mut chat = Chat::new(true);
    chat.steer_now();
    let settled = chat.settle(SteerOutcome::Uncertain);
    assert!(kinds(&settled).is_empty(), "no rejection, no send");
    assert!(chat.queue_ids().is_empty(), "nothing to Steer again");
}

#[test]
fn a_held_steer_is_dropped_by_its_user_steer() {
    let mut chat = Chat::new(true);
    chat.steer_now();
    chat.settle(SteerOutcome::Uncertain);
    chat.apply(landed());
    assert!(
        !kinds(&chat.end_turn()).contains(&"dispatch"),
        "it landed: never sent again"
    );
}

#[test]
fn a_held_steer_that_never_landed_sends_once_at_its_turn_end() {
    let mut chat = Chat::new(true);
    chat.steer_now();
    chat.settle(SteerOutcome::Uncertain);
    assert_eq!(kinds(&chat.end_turn()), ["dispatch"]);
    assert_eq!(
        chat.state.messages["s1"][0].blocks,
        [json!({ "type": "text", "text": "use staging" })]
    );
}

#[test]
fn retry_re_sends_the_turns_prompt_not_a_steer() {
    let messages: Vec<super::types::ChatMessage> = serde_json::from_value(json!([
        { "id": "turn:t1", "role": "user", "blocks": [{ "type": "text", "text": "matrix hold" }], "streaming": false, "timestamp": 1 },
        { "id": "steer:q-1", "role": "user", "blocks": [{ "type": "text", "text": "use staging" }], "streaming": false, "timestamp": 2, "steered": true }
    ]))
    .unwrap();
    assert_eq!(
        super::queries::last_own_user_prompt_blocks(&messages),
        Some(&[json!({ "type": "text", "text": "matrix hold" })][..])
    );
    assert_eq!(super::queries::last_own_user_prompt_id(&messages), Some("turn:t1"));
}

#[test]
fn every_held_steer_of_a_turn_is_kept_and_sent_in_order() {
    let mut chat = Chat::new(true);
    chat.state.prompt_queues.get_mut("s1").unwrap().push(json!({
        "id": "q-two", "blocks": [{ "type": "text", "text": "and the docs" }], "createdAt": 2
    }));
    chat.steer_now();
    chat.settle(SteerOutcome::Uncertain);
    chat.apply(Event::SendQueuedPromptNow("s1".into(), json!("q-two")));
    chat.settle_id("q-two", SteerOutcome::Uncertain);
    assert!(chat.queue_ids().is_empty());
    assert_eq!(kinds(&chat.end_turn()), ["dispatch"]);
    assert_eq!(
        chat.state.messages["s1"][0].blocks,
        [json!({ "type": "text", "text": "use staging" })]
    );
    assert_eq!(
        chat.queue_ids(),
        [json!("q-two")],
        "the second waits for the next turn end"
    );
}

#[test]
fn closing_the_chat_discards_its_held_steers() {
    let mut chat = Chat::new(true);
    chat.steer_now();
    chat.settle(SteerOutcome::Uncertain);
    assert!(chat.state.book.parked_steers.contains_key("s1"));
    // The agent's close reply is in: the local close runs and drops the queue.
    chat.state.sessions.get_mut("s1").unwrap().status = super::types::SessionStatus::Closed;
    chat.apply(Event::CloseSession("s1".into()));
    assert!(!chat.state.book.parked_steers.contains_key("s1"));
}

/// A second queued prompt, `q-two`, behind `q-steer`.
fn with_second(chat: &mut Chat) {
    chat.state.prompt_queues.get_mut("s1").unwrap().push(json!({
        "id": "q-two", "blocks": [{ "type": "text", "text": "and the docs" }], "createdAt": 2
    }));
}

#[test]
fn two_steers_out_at_once_settle_each_their_own_item() {
    let mut chat = Chat::new(true);
    with_second(&mut chat);
    chat.steer_now();
    assert_eq!(
        kinds(&chat.apply(Event::SendQueuedPromptNow("s1".into(), json!("q-two")))),
        ["steer"]
    );
    // The first lands; the second is still out, so nothing flushes yet.
    assert!(kinds(&chat.settle(SteerOutcome::Injected)).is_empty());
    assert!(chat.queue_ids().is_empty());
    let failed = chat.settle_id(
        "q-two",
        SteerOutcome::Failed {
            message: "agent busy".into(),
        },
    );
    assert_eq!(kinds(&failed), ["rejected"]);
    assert_eq!(chat.queue_ids(), [json!("q-two")], "the failed one stays retryable");
    assert!(chat.state.book.steers.is_empty());
}

#[test]
fn a_reply_for_another_steer_leaves_this_one_out() {
    let mut chat = Chat::new(true);
    chat.steer_now();
    assert!(chat.settle_id("q-other", SteerOutcome::Injected).is_empty());
    assert_eq!(chat.state.book.steers["s1"].len(), 1);
}

#[test]
fn a_steer_reply_after_the_chat_closed_brings_nothing_back() {
    let mut chat = Chat::new(true);
    chat.steer_now();
    chat.state.sessions.get_mut("s1").unwrap().status = super::types::SessionStatus::Closed;
    chat.apply(Event::CloseSession("s1".into()));
    let late = chat.settle(SteerOutcome::Failed { message: "gone".into() });
    assert!(kinds(&late).is_empty());
    assert!(!chat.state.prompt_queues.contains_key("s1"));
}

#[test]
fn a_fallback_waits_for_the_other_steer_out_even_past_the_turn_end() {
    let mut chat = Chat::new(true);
    with_second(&mut chat);
    chat.steer_now();
    chat.apply(Event::SendQueuedPromptNow("s1".into(), json!("q-two")));
    // A's turn already ended on the host; B is still out.
    assert!(kinds(&chat.settle(SteerOutcome::PromptRequired)).is_empty());
    assert!(
        !kinds(&chat.end_turn()).contains(&"dispatch"),
        "A waits for B, a turn end does not send it"
    );
    // B lands: A goes now, once.
    assert_eq!(kinds(&chat.settle_id("q-two", SteerOutcome::Injected)), ["dispatch"]);
    assert!(!chat.state.book.send_now.contains_key("s1"));
}

#[test]
fn a_fallback_goes_once_the_last_steer_fails_too() {
    let mut chat = Chat::new(true);
    with_second(&mut chat);
    chat.steer_now();
    chat.apply(Event::SendQueuedPromptNow("s1".into(), json!("q-two")));
    chat.end_turn();
    chat.settle(SteerOutcome::PromptRequired);
    let failed = chat.settle_id(
        "q-two",
        SteerOutcome::Failed {
            message: "agent busy".into(),
        },
    );
    assert_eq!(kinds(&failed), ["rejected", "dispatch"]);
    assert_eq!(chat.queue_ids(), [json!("q-two")]);
}

#[test]
fn a_fallback_goes_when_the_agents_own_work_stops() {
    let mut chat = Chat::new(true);
    with_second(&mut chat);
    chat.steer_now();
    chat.apply(Event::SendQueuedPromptNow("s1".into(), json!("q-two")));
    chat.end_turn();
    chat.settle(SteerOutcome::PromptRequired);
    let working = |working| {
        Event::AgentWorking(super::turn::AgentWorkingEvent {
            agent_id: "agent-1".into(),
            session_id: "s1".into(),
            working,
        })
    };
    chat.apply(working(true));
    // The last steer is back while the agent works on its own: A still waits.
    let failed = chat.settle_id(
        "q-two",
        SteerOutcome::Failed {
            message: "agent busy".into(),
        },
    );
    assert_eq!(kinds(&failed), ["rejected"]);
    assert_eq!(
        kinds(&chat.apply(working(false))),
        ["dispatch"],
        "A goes once that work stops"
    );
    assert_eq!(chat.queue_ids(), [json!("q-two")]);
}
