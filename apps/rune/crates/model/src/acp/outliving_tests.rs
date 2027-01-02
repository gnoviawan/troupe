use serde_json::{Value, json};

use super::{Env, Event, State, step};
use crate::Ids;

struct Counter(u32);

impl Ids for Counter {
    fn next_id(&mut self) -> String {
        self.0 += 1;
        format!("id-{}", self.0)
    }
}

fn apply(state: &mut State, event: Value) {
    let event: Event = serde_json::from_value(event).expect("an event");
    let mut ids = Counter(0);
    let mut env = Env { now: 1_000.0, ids: &mut ids, server_history: true };
    step(state, event, &mut env);
}

fn state() -> State {
    let mut s = State::default();
    let session = json!({ "id": "s1", "agentId": "a1", "status": "active", "title": null, "activeTurn": false, "openTurnId": null, "lastError": null });
    s.sessions.insert("s1".into(), serde_json::from_value(session).expect("a session"));
    s
}

fn elicit(id: &str, open: bool, seq: Option<u32>) -> Value {
    let mut request = json!({ "agentId": "a1", "sessionId": "s1", "requestId": id, "mode": "form", "message": "Where?", "fields": [] });
    if open {
        request["asyncDelivery"] = json!(true);
    }
    json!({ "_onElicitationRequest": [request, seq] })
}

fn ask(id: &str, child: Option<&str>) -> Value {
    let mut request = json!({ "agentId": "a1", "sessionId": "s1", "requestId": id, "options": [] });
    if let Some(child) = child {
        request["subagentId"] = json!(child);
    }
    json!({ "_onPermissionRequest": [request, null] })
}

fn end(turn: &str, reason: &str, kept: &[&str]) -> Value {
    let mut event = json!({ "agentId": "a1", "sessionId": "s1", "stopReason": reason, "turnId": turn });
    if !kept.is_empty() {
        event["keptPermissions"] = json!(kept);
    }
    json!({ "_onPromptComplete": [event, null] })
}

fn child(id: &str, activity: &str) -> Value {
    let call = format!("termul-subagent:{id}");
    let mut record = json!({
        "id": id, "rootSessionId": "s1", "dispatchToolCallId": call, "source": "acp-rfd",
        "title": "Explore", "background": false, "activity": activity,
        "caps": { "stop": null, "transcript": "live", "liveProgress": true, "usage": true },
    });
    if activity == "idle" {
        record["end"] = json!({ "reason": "completed" });
    }
    json!({ "_onToolCallUpdate": [{ "agentId": "a1", "sessionId": "s1",
        "update": { "toolCallId": call, "_meta": { "termul/subagent": record } } }, null] })
}

fn closed() -> Value {
    json!({ "_onSessionClosed": { "agentId": "a1", "sessionId": "s1" } })
}

fn questions(s: &State) -> Vec<&str> {
    s.pending_elicitations.keys().map(String::as_str).collect()
}

fn approvals(s: &State) -> Vec<&str> {
    s.pending_permissions.keys().map(String::as_str).collect()
}

#[test]
fn an_async_question_outlives_turns_and_goes_with_its_session() {
    let mut s = state();
    apply(&mut s, elicit("open", true, Some(1)));
    apply(&mut s, elicit("blocking", false, Some(2)));
    let saved = serde_json::to_value(&s.pending_elicitations).unwrap();
    assert_eq!(saved["open"]["asyncDelivery"], true);
    assert!(saved["blocking"].get("asyncDelivery").is_none(), "absent when unset");
    apply(&mut s, end("t1", "end_turn", &[]));
    apply(&mut s, end("t2", "cancelled", &[]));
    assert_eq!(questions(&s), ["open"]);
    apply(&mut s, elicit("blocking", false, Some(3)));
    apply(&mut s, closed());
    assert_eq!(questions(&s), ["blocking"], "a blocking one keeps its old course");
}

#[test]
fn a_refused_answer_brings_an_async_question_back_as_one() {
    let mut s = state();
    apply(&mut s, elicit("open", true, None));
    let mut fx = Vec::new();
    s.respond_elicitation("open", "accept".into(), None, &mut fx);
    let Some(super::Effect::Answer(answer)) = fx.pop() else { panic!("an answer") };
    s.on_answer_failed(answer, "no", None, &mut fx);
    apply(&mut s, end("t1", "end_turn", &[]));
    assert_eq!(questions(&s), ["open"]);
}

#[test]
fn a_turn_end_keeps_the_approvals_it_names() {
    let mut s = state();
    apply(&mut s, ask("own", None));
    apply(&mut s, ask("kid", Some("c1")));
    apply(&mut s, ask("dropped", Some("c2")));
    apply(&mut s, end("t1", "end_turn", &["kid"]));
    assert_eq!(approvals(&s), ["kid"]);
    apply(&mut s, end("t2", "cancelled", &[]));
    assert!(approvals(&s).is_empty());
}

#[test]
fn a_childs_approvals_go_when_it_stops_working() {
    for over in ["idle", "unknown"] {
        let mut s = state();
        apply(&mut s, ask("own", None));
        apply(&mut s, ask("one", Some("c1")));
        apply(&mut s, ask("two", Some("c2")));
        apply(&mut s, child("c1", "requires_action"));
        assert_eq!(approvals(&s).len(), 3);
        apply(&mut s, child("c1", over));
        assert_eq!(approvals(&s), ["own", "two"], "{over}");
        apply(&mut s, closed());
        assert!(approvals(&s).is_empty());
    }
}

#[test]
fn a_replay_does_not_bring_back_an_async_question_the_host_left_out() {
    let mut s = state();
    s.note_listed_prompts("s1", 10);
    apply(&mut s, elicit("listed", true, None));
    apply(&mut s, elicit("over", true, Some(8)));
    apply(&mut s, elicit("listed", true, Some(9)));
    apply(&mut s, elicit("new", true, Some(11)));
    apply(&mut s, elicit("blocking", false, Some(7)));
    assert_eq!(questions(&s), ["blocking", "listed", "new"]);
    assert_eq!(s.blocking_elicitation("s1").map(|e| e.request_id.as_str()), Some("blocking"));
    assert_eq!(s.async_question("s1").map(|(e, more)| (e.request_id.as_str(), more)), Some(("listed", 1)));
    assert!(s.async_question("s2").is_none());
}
