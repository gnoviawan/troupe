use serde_json::json;

use super::*;

fn content(value: Value) -> Map<String, Value> {
    value.as_object().cloned().unwrap()
}

fn choice(name: &str, title: &str) -> Value {
    json!({ "name": name, "kind": "enum", "title": title, "options": [
        { "value": "stg", "label": "Staging" },
        { "value": OWN_ANSWER_OPTION, "label": OWN_ANSWER_OPTION },
    ] })
}

#[test]
fn answers_read_as_quoted_questions() {
    for suffix in OWN_ANSWER_SUFFIXES {
        let own = format!("question_0{suffix}");
        let request = json!({ "message": "Where? (+1 more)", "fields": [
            choice("question_0", "Where?"),
            { "name": own, "kind": "string", "title": "Additional answer or note" },
            { "name": "question_1", "kind": "string", "title": "Why?" },
        ] });
        let both = content(json!({ "question_0": "stg", "question_1": " It is safe " }));
        assert_eq!(
            render(&request, &both).as_deref(),
            Some("> Where?\n\nStaging\n\n> Why?\n\nIt is safe")
        );
        let typed = content(json!({ "question_0": OWN_ANSWER_OPTION, own.as_str(): "Local" }));
        assert_eq!(
            render(&request, &typed).as_deref(),
            Some("> Where?\n\nLocal")
        );
        let none = content(json!({ "question_0": OWN_ANSWER_OPTION, "question_1": "  " }));
        assert_eq!(render(&request, &none), None);
    }
}

#[test]
fn questions_keep_their_numeric_order_and_fall_back_to_the_message() {
    let request = json!({ "fields": [
        { "name": "question_10", "kind": "string", "title": "Ten" },
        { "name": "question_2", "kind": "string", "title": "Two" },
    ] });
    let both = content(json!({ "question_10": "b", "question_2": "a" }));
    assert_eq!(
        render(&request, &both).as_deref(),
        Some("> Two\n\na\n\n> Ten\n\nb")
    );
    let one = json!({ "message": "Ready?", "fields": [{ "name": "q", "kind": "string" }] });
    assert_eq!(
        render(&one, &content(json!({ "q": "Yes" }))).as_deref(),
        Some("> Ready?\n\nYes")
    );
}

#[tokio::test]
async fn other_answers_are_left_to_the_caller() {
    let acp = Arc::new(AcpManager::new(vec![]));
    let relay = Arc::new(WsRelaySink::new());
    let agent = AgentId("a".into());
    let ticket = |id: &str, open: bool| {
        json!({ "agentId": "a", "sessionId": "s", "requestId": id, "asyncDelivery": open,
            "fields": [{ "name": "q", "kind": "string", "title": "Q" }] })
    };
    relay
        .elicitations()
        .register_event(&ticket("blocking", false));
    relay.elicitations().register_event(&ticket("open", true));
    let body = content(json!({ "q": "yes" }));
    assert!(
        deliver(&acp, &relay, &agent, "blocking", "accept", Some(&body))
            .await
            .is_none()
    );
    assert!(deliver(&acp, &relay, &agent, "open", "cancel", None)
        .await
        .is_none());
    let other = AgentId("b".into());
    assert!(deliver(&acp, &relay, &other, "open", "accept", Some(&body))
        .await
        .is_none());
    // A failure leaves the question open.
    let failed = deliver(&acp, &relay, &agent, "open", "accept", Some(&body)).await;
    assert!(matches!(failed, Some(Err(_))));
    assert_eq!(relay.elicitations().pending_requests("s").len(), 2);
    assert_eq!(relay.elicitations().blocking("s").len(), 1);
}
