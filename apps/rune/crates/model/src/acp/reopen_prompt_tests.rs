//! A send typed while a stopped chat reopens from its history queues behind the open
//! (`runPromptTurn`'s `openingHistoryIds` gate) instead of failing on the closed record.

use serde_json::json;

use super::{Effect, Env, Event, OpenHistoryRequest, State, step};
use crate::Ids;

struct Counter(u32);

impl Ids for Counter {
    fn next_id(&mut self) -> String {
        self.0 += 1;
        format!("id{}", self.0)
    }
}

fn stopped_chat() -> State {
    let mut value = serde_json::to_value(State::default()).expect("a state");
    value["sessions"] = json!({
        "s1": { "id": "s1", "agentId": "agent-1", "status": "closed", "title": null,
                "activeTurn": false, "openTurnId": null, "lastError": null }
    });
    value["sessionIndex"] = json!([{ "id": "s1", "agentId": "agent-1" }]);
    serde_json::from_value(value).expect("a state")
}

fn run(state: &mut State, event: Event) -> Vec<Effect> {
    let mut ids = Counter(0);
    let mut env = Env { now: 1_000.0, ids: &mut ids, server_history: true };
    step(state, event, &mut env)
}

fn rejected(effects: &[Effect]) -> bool {
    effects.iter().any(|e| matches!(e, Effect::ActionRejected { .. }))
}

fn dispatched(effects: &[Effect]) -> bool {
    effects.iter().any(|e| matches!(e, Effect::DispatchPrompt { .. }))
}

#[test]
fn a_send_to_a_stopped_chat_is_refused_when_nothing_reopens_it() {
    let mut state = stopped_chat();
    let fx = run(&mut state, Event::SendPrompt("s1".into(), "hello".into()));
    assert!(rejected(&fx), "a closed chat with no open in flight refuses the send");
    assert!(state.prompt_queues.get("s1").is_none_or(Vec::is_empty));
}

#[test]
fn a_send_during_a_reopen_queues_until_the_open_ends() {
    let mut state = stopped_chat();
    run(&mut state, Event::OpenHistorySession(OpenHistoryRequest("s1".into(), None, 7)));
    assert!(state.history_opening("s1"), "the reopen is in flight");
    let fx = run(&mut state, Event::SendPrompt("s1".into(), "hello".into()));
    assert!(!rejected(&fx), "the send is not refused: {fx:?}");
    assert!(!dispatched(&fx), "nothing goes to the old agent");
    assert_eq!(state.prompt_queues.get("s1").map(Vec::len), Some(1), "the prompt waits in the queue");
}

/// The error of a queued message waits for the sign-in it leads to, as one sent by hand does.
#[test]
fn a_queued_message_refused_for_the_sign_in_reports_it_after_signing_in() {
    let mut value = serde_json::to_value(State::default()).expect("a state");
    value["sessions"] = json!({ "s1": { "id": "s1", "agentId": "agent-1", "status": "active", "title": null, "activeTurn": false, "openTurnId": null, "lastError": null } });
    value["agents"] = json!({ "agent-1": { "id": "agent-1", "authMethods": [{ "id": "login", "name": "Log in" }] } });
    value["agentStatus"] = json!({ "agent-1": "connected" });
    let mut state: State = serde_json::from_value(value).expect("a state");
    let turn = |fx: &[Effect]| fx.iter().find_map(|e| match e { Effect::DispatchPrompt { turn_id, .. } => Some(turn_id.clone()), _ => None });
    let toasted = |fx: &[Effect]| fx.iter().any(|e| matches!(e, Effect::Toast { .. }));
    let settle = |turn_id: String, outcome| Event::PromptSettled(super::prompt::PromptSettled { session_id: "s1".into(), turn_id, outcome });
    let first = turn(&run(&mut state, Event::SendPrompt("s1".into(), "one".into()))).expect("sent");
    run(&mut state, Event::SendPrompt("s1".into(), "two".into()));
    run(&mut state, settle(first.clone(), super::prompt::DispatchOutcome::Answered(json!("end_turn"))));
    let done = json!({ "_onPromptComplete": [{ "agentId": "agent-1", "sessionId": "s1", "turnId": first, "stopReason": "end_turn" }, null] });
    let mut fx = run(&mut state, serde_json::from_value(done).expect("an event"));
    while turn(&fx).is_none() {
        let end = fx.iter().find_map(|e| match e { Effect::EndTurn(end) => Some(end.clone()), _ => None }).expect("the turn ends");
        fx = run(&mut state, Event::TurnEnd(end));
    }
    let refused = super::prompt::DispatchOutcome::Failed { message: "not signed in".into(), agent_dead: false, code: Some("agent_auth_required".into()) };
    let fx = run(&mut state, settle(turn(&fx).expect("the queued one"), refused));
    let sign_in = fx.iter().find(|e| matches!(e, Effect::Authenticate { .. })).cloned().expect("a sign-in");
    assert!(!toasted(&fx), "not before the sign-in: {fx:?}");
    let fx = run(&mut state, Event::AgentCommandDone(sign_in, json!(null)));
    assert!(toasted(&fx), "{fx:?}");
}
