use agent_client_protocol::v1::schema::{CreateElicitationRequest, ElicitationMode};

use super::*;
use crate::acp::events::{elicitation_allow_other, elicitation_fields, ElicitationField};

fn question(header: &str, prompt: &str, other: bool) -> Value {
    let mut options = vec![
        json!({ "const": "Prod", "title": "Prod", "description": "live" }),
        json!({ "const": "Dev", "title": "Dev" }),
    ];
    if other {
        options.push(json!({ "const": OTHER, "title": OTHER, "description": OTHER_HINT }));
    }
    let mut field = json!({ "title": prompt, "type": "string", "oneOf": options,
        "_meta": { "codex": { "isOther": other, "isSecret": false } } });
    if !header.is_empty() {
        field["description"] = json!(header);
    }
    field
}

fn note(id: &str) -> Value {
    json!({ "type": "string", "title": "Additional answer or note",
        "_meta": { "codex": { "questionId": id, "role": "user_note", "isSecret": false } } })
}

fn free(prompt: &str) -> Value {
    json!({ "title": prompt, "type": "string",
        "_meta": { "codex": { "isOther": false, "isSecret": false } } })
}

fn form(properties: Value) -> Value {
    json!({ "sessionId": "s", "toolCallId": "call_1", "mode": "form",
        "message": "Codex needs your input to continue.",
        "requestedSchema": { "type": "object", "properties": properties },
        "_meta": { "codex": { "autoResolutionMs": null } } })
}

fn two() -> Value {
    let mut params = form(json!({
        "env": question("Env", "Which environment?", true), "env_note": note("env"),
        "abc": question("Two", "Second?", false),
    }));
    params["requestedSchema"]["required"] = json!(["env", "abc"]);
    params
}

fn fields(params: &Value) -> Vec<ElicitationField> {
    let request: CreateElicitationRequest = serde_json::from_value(params.clone()).unwrap();
    let ElicitationMode::Form(form) = &request.mode else {
        panic!("no form");
    };
    elicitation_fields(
        &form.requested_schema,
        elicitation_allow_other(request.meta.as_ref()),
    )
    .unwrap()
}

fn answered(params: Value, content: Value) -> Value {
    let mut params = params;
    let asked = translate(&mut params).unwrap();
    let mut frame = json!({ "id": 0, "result": { "action": "accept", "content": content } });
    asked.answer(&mut frame);
    frame["result"]["content"].clone()
}

fn untouched(params: Value) {
    let mut same = params.clone();
    assert!(translate(&mut same).is_none(), "{params}");
    assert_eq!(same, params);
}

#[test]
fn questions_take_the_steppers_shape() {
    let mut params = two();
    translate(&mut params).unwrap();
    assert_eq!(params["_meta"], two()["_meta"]);
    assert_eq!(params["toolCallId"], "call_1");
    let fields = fields(&params);
    let seen: Vec<_> = fields
        .iter()
        .map(|f| (f.name.as_str(), f.kind.as_str(), f.required))
        .collect();
    assert_eq!(
        seen,
        [
            ("env", "enum", true),
            ("abc", "enum", true),
            ("env_custom", "string", false)
        ]
    );
    assert_eq!(fields[0].title.as_deref(), Some("Env"));
    assert_eq!(fields[0].description.as_deref(), Some("Which environment?"));
    let options: Vec<_> = fields[0]
        .options
        .iter()
        .map(|o| (o.value.as_str(), o.description.as_deref()))
        .collect();
    assert_eq!(options, [("Prod", Some("live")), ("Dev", Some(""))]);
}

#[test]
fn answers_go_back_in_codexs_fields() {
    assert_eq!(
        answered(two(), json!({ "env": "Prod", "abc": "Dev" })),
        json!({ "env": "Prod", "abc": "Dev" })
    );
    let own = json!({ "env": OTHER, "env_note": "mine" });
    assert_eq!(answered(two(), json!({ "env_custom": "mine" })), own);
    assert_eq!(answered(two(), json!({ "env": "mine" })), own);
    assert_eq!(
        answered(two(), json!({ "env": "Dev", "env_custom": "soon" })),
        json!({ "env": "Dev", "env_note": "soon" })
    );
    assert_eq!(answered(two(), json!({})), json!({}));
}

#[test]
fn a_refusal_passes_as_it_is() {
    for frame in [
        json!({ "id": 0, "result": { "action": "cancel" } }),
        json!({ "id": 0, "result": { "action": "accept" } }),
        json!({ "id": 0, "error": { "code": -32601, "message": "no" } }),
    ] {
        let mut same = frame.clone();
        translate(&mut two()).unwrap().answer(&mut same);
        assert_eq!(same, frame);
    }
}

#[test]
fn async_questions_keep_their_delivery() {
    let mut params = form(json!({
        "question_0": question("", "Which?", true), "question_0_note": note("question_0"),
        "question_1": free("Why?"),
    }));
    params["_meta"] = json!({ "codex": { "delivery": "async" } });
    let before = params.clone();
    translate(&mut params).unwrap();
    assert_eq!(params["_meta"], before["_meta"]);
    let fields = fields(&params);
    let seen: Vec<_> = fields
        .iter()
        .map(|f| (f.name.as_str(), f.kind.as_str()))
        .collect();
    assert_eq!(
        seen,
        [
            ("question_0", "enum"),
            ("question_0_custom", "string"),
            ("question_1", "string")
        ]
    );
    assert_eq!(fields[0].title.as_deref(), Some("Which?"));
    assert_eq!(fields[0].description, None);
    assert_eq!(answered(before.clone(), json!({})), json!({}));
    assert_eq!(
        answered(
            before,
            json!({ "question_0": "Dev", "question_1": "because" })
        ),
        json!({ "question_0": "Dev", "question_1": "because" })
    );
}

#[test]
fn a_renamed_note_field_is_found_by_its_question() {
    let params = form(json!({ "q": question("H", "Q?", true), "q_note1": note("q") }));
    assert_eq!(
        answered(params, json!({ "q_custom": "x" })),
        json!({ "q": OTHER, "q_note1": "x" })
    );
}

#[test]
fn forms_the_stepper_should_not_take_stay() {
    let mut secret = two();
    secret["requestedSchema"]["properties"]["abc"]["_meta"]["codex"]["isSecret"] = json!(true);
    untouched(secret);
    let mut secret_note = two();
    secret_note["requestedSchema"]["properties"]["env_note"]["_meta"]["codex"]["isSecret"] =
        json!(true);
    untouched(secret_note);

    untouched(form(json!({ "a": free("Why?") })));
    untouched(form(json!({ "a": free("Why?"),
        "b": question("H", "Q?", true), "b_note": note("b") })));
    untouched(form(
        json!({ "a": question("H", "Q?", false), "a_custom": question("H", "R?", false) }),
    ));
    untouched(form(
        json!({ "troupe_plan_review": question("H", "Q?", false) }),
    ));

    let mut foreign = two();
    foreign["_meta"] = Value::Null;
    untouched(foreign);
    untouched(form(json!({ "email": { "type": "string" } })));
    untouched(json!({ "sessionId": "s", "mode": "url", "url": "https://x", "message": "m" }));
}
