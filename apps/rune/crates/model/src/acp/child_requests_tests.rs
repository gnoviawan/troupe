use serde_json::{Value, json};

use super::answer::Answer;
use super::{Effect, Env, Event, State, step};
use crate::Ids;

struct Counter(u64);

impl Ids for Counter {
    fn next_id(&mut self) -> String {
        self.0 += 1;
        format!("id-{}", self.0)
    }
}

fn chat() -> State {
    serde_json::from_value(json!({
        "sessions": { "s1": {
            "id": "s1", "agentId": "agent-1", "cwd": "/work", "status": "active",
            "title": null, "activeTurn": true, "openTurnId": null, "createdAt": 1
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
    .expect("a state")
}

fn run(state: &mut State, event: Event) -> Vec<Effect> {
    let mut ids = Counter(0);
    let mut env = Env {
        now: 1_000.0,
        ids: &mut ids,
        server_history: true,
    };
    step(state, event, &mut env)
}

fn apply(state: &mut State, event: Value) -> Vec<Effect> {
    run(state, serde_json::from_value(event).expect("an event"))
}

/// One request of each kind, named `p-<tag>`, `q-<tag>` and `e-<tag>`.
fn ask(state: &mut State, tag: &str, child: Option<&str>, seq: Option<f64>) {
    let with = |mut body: Value| {
        body["agentId"] = json!("agent-1");
        body["sessionId"] = json!("s1");
        if let Some(child) = child {
            body["subagentId"] = json!(child);
        }
        body
    };
    let permission = with(json!({
        "requestId": format!("p-{tag}"),
        "toolCall": { "toolCallId": "call-1", "title": "Edit" },
        "options": [{ "optionId": "allow", "name": "Allow", "kind": "allow_once" }],
    }));
    let question = with(json!({
        "questionId": format!("q-{tag}"), "question": "Which?",
        "options": [{ "value": "a", "label": "A" }],
    }));
    let elicitation = with(json!({
        "requestId": format!("e-{tag}"), "mode": "form", "message": "Pick", "fields": [],
    }));
    apply(state, json!({ "_onPermissionRequest": [permission, seq] }));
    apply(state, json!({ "_onQuestionRequest": [question, seq] }));
    apply(
        state,
        json!({ "_onElicitationRequest": [elicitation, seq] }),
    );
}

fn end(state: &mut State, turn: &str, reason: &str) {
    apply(
        state,
        json!({ "_onPromptComplete": [{
            "agentId": "agent-1", "sessionId": "s1", "stopReason": reason, "turnId": turn,
        }, 50] }),
    );
}

fn pending(state: &State) -> Vec<&str> {
    state
        .pending_permissions
        .keys()
        .chain(state.pending_questions.keys())
        .chain(state.pending_elicitations.keys())
        .map(String::as_str)
        .collect()
}

fn answer(effects: Vec<Effect>) -> Answer {
    effects
        .into_iter()
        .find_map(|effect| match effect {
            Effect::Answer(answer) => Some(answer),
            _ => None,
        })
        .expect("an answer")
}

const KEPT: [&str; 3] = ["p-kid", "q-kid", "e-kid"];

#[test]
fn child_requests_stay_across_a_turn_end_and_take_answers() {
    let mut state = chat();
    ask(&mut state, "kid", Some("kid"), Some(5.0));
    ask(&mut state, "own", None, Some(6.0));
    end(&mut state, "t1", "end_turn");
    assert_eq!(pending(&state), KEPT);
    end(&mut state, "t2", "end_turn");
    assert_eq!(pending(&state), KEPT);
    for event in [
        json!({ "respondPermission": ["p-kid", "allow"] }),
        json!({ "answerQuestion": ["q-kid", ["a"]] }),
        json!({ "respondElicitation": ["e-kid", "accept"] }),
    ] {
        assert_eq!(answer(apply(&mut state, event)).agent_id(), "agent-1");
    }
    assert!(pending(&state).is_empty());
}

#[test]
fn child_requests_after_the_turn_end_are_held() {
    let mut state = chat();
    end(&mut state, "t1", "end_turn");
    ask(&mut state, "kid", Some("kid"), Some(60.0));
    assert_eq!(pending(&state), KEPT);
    end(&mut state, "t2", "end_turn");
    assert_eq!(pending(&state), KEPT);
}

#[test]
fn the_host_withdraws_child_requests_one_by_one() {
    let mut state = chat();
    ask(&mut state, "kid", Some("kid"), Some(5.0));
    end(&mut state, "t1", "end_turn");
    apply(
        &mut state,
        json!({ "_onPermissionResolved": { "requestId": "p-kid" } }),
    );
    apply(
        &mut state,
        json!({ "_onQuestionCancelled": { "questionId": "q-kid" } }),
    );
    assert_eq!(pending(&state), ["e-kid"]);
    let sent = answer(apply(
        &mut state,
        json!({ "respondElicitation": ["e-kid", "accept"] }),
    ));
    apply(
        &mut state,
        json!({ "_onElicitationCancelled": { "requestId": "e-kid" } }),
    );
    run(&mut state, Event::AnswerFailed(sent, "gone".into(), None));
    assert!(
        pending(&state).is_empty(),
        "a withdrawn form does not come back"
    );
}

#[test]
fn a_refused_answer_brings_a_child_request_back_marked() {
    let mut state = chat();
    ask(&mut state, "kid", Some("kid"), None);
    let sent = answer(apply(
        &mut state,
        json!({ "respondPermission": ["p-kid", "allow"] }),
    ));
    run(
        &mut state,
        Event::AnswerFailed(sent, "offline".into(), None),
    );
    end(&mut state, "t1", "end_turn");
    assert_eq!(pending(&state), KEPT);
}

#[test]
fn closing_the_chat_drops_child_requests() {
    let mut state = chat();
    ask(&mut state, "kid", Some("kid"), Some(5.0));
    end(&mut state, "t1", "end_turn");
    apply(
        &mut state,
        json!({ "_onSessionClosed": { "agentId": "agent-1", "sessionId": "s1" } }),
    );
    assert!(pending(&state).is_empty());
}

#[test]
fn a_replay_under_the_listed_head_adds_no_child_request() {
    let mut state = chat();
    state.note_listed_requests("s1", 20);
    ask(&mut state, "old", Some("kid"), Some(10.0));
    assert!(pending(&state).is_empty());
    ask(&mut state, "kid", Some("kid"), None);
    assert_eq!(pending(&state), KEPT, "the host's list installs them");
    ask(&mut state, "new", Some("kid"), Some(21.0));
    assert_eq!(pending(&state).len(), 6);
}
