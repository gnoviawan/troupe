//! A turn's question and steps, as a client reads and answers them.

use super::*;
use crate::web::permissions::QuestionRendezvous;
use crate::web::sink::{AcpEvent, EventSink};

/// The turn `id` as a page of `group` shows it.
async fn shown(env: &HandlerEnv, group: &str, id: &Value) -> Value {
    let page = json!({ "groupId": group });
    let page = ok(env, "crew_group_messages", None, page).await;
    let entries = page["entries"].as_array().unwrap();
    entries
        .iter()
        .find(|entry| &entry["id"] == id)
        .unwrap()
        .clone()
}

#[tokio::test]
async fn a_question_in_a_group_is_answered_from_another_connection() {
    let (release, held) = tokio::sync::oneshot::channel();
    let (entered, runs) = tokio::sync::oneshot::channel();
    let turns = vec![FakeTurn::Hold {
        release: held,
        entered,
    }];
    let host = host_with("rm-ask", turns);
    let env = &host.env;
    env.relay
        .set_question_rendezvous(Arc::new(QuestionRendezvous::new(Arc::clone(&env.acp))));
    let message = json!({ "groupId": "rm-ask-group", "text": "Go", "mentions": [] });
    let sent = ok(env, "crew_group_send", Some("ask-1"), message).await;
    let turn = &sent["entries"][1]["id"];
    runs.await.unwrap();
    env.relay.emit(&AcpEvent {
        sid: Some("rm-ask-launch".to_string()),
        type_: "acp:question_request",
        payload: json!({
            "agentId": "helper", "sessionId": "rm-ask-launch", "questionId": "rm-q-1",
            "question": "Ship it?", "options": [{ "value": "Yes", "label": "Yes" }]
        }),
    });
    let question = shown(env, "rm-ask-group", turn).await["question"].clone();
    assert_eq!(
        question,
        json!({
            "questionId": "rm-q-1", "agentId": "helper", "text": "Ship it?",
            "options": [{ "label": "Yes" }], "multiSelect": false, "allowFreeText": false
        })
    );

    let (tx, _out) = test_outbound();
    let subs = Arc::new(Subscriptions::default());
    let other = test_env(&env.acp, &env.relay, &env.registry, &tx, &subs);
    let answer = json!({
        "agentId": question["agentId"], "questionId": question["questionId"], "values": ["Yes"]
    });
    ok(&other, "answer_question", Some("ask-2"), answer).await;
    let turn_now = shown(env, "rm-ask-group", turn).await;
    assert_eq!(turn_now["question"], Value::Null);
    assert_eq!(turn_now["state"], "running");
    release.send(()).unwrap();
    ended(env, "rm-ask-group", turn).await;
}

#[tokio::test]
async fn the_steps_of_a_turn_are_read_by_its_id() {
    let host = host("rm-steps");
    let env = &host.env;
    let message = json!({ "groupId": "rm-steps-group", "text": "Go", "mentions": [] });
    let sent = ok(env, "crew_group_send", Some("steps-1"), message).await;
    let turn = &sent["entries"][1]["id"];
    ended(env, "rm-steps-group", turn).await;
    // This host keeps no chat history.
    let steps = ok(env, "crew_turn_steps", None, json!({ "turnId": turn })).await;
    assert_eq!(steps, json!({ "steps": [] }));

    let unknown = json!({ "turnId": "nothing" });
    assert_eq!(
        code(env, "crew_turn_steps", None, unknown).await,
        "not_found"
    );
    for malformed in [json!({}), json!({ "turnId": turn, "limit": 5 })] {
        assert_eq!(
            code(env, "crew_turn_steps", None, malformed).await,
            "VALIDATION_ERROR"
        );
    }
    let Host {
        env, _installed, ..
    } = host;
    drop(_installed);
    let steps = json!({ "turnId": "nothing" });
    assert_eq!(
        code(&env, "crew_turn_steps", None, steps).await,
        "CREW_ROOMS_UNAVAILABLE"
    );
}
