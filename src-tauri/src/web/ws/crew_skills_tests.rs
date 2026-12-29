#![allow(clippy::unwrap_used, clippy::expect_used)]
//! What a client gets back from the skill requests. What they do is covered by
//! `crate::crew::skills`.

use super::*;

const MEMBER: &str = "ws-skills-test";

async fn asks(request: &str, payload: Value) -> WsReply {
    handle_crew_skills("s1".into(), request, payload).await
}

fn new_skill(name: &str) -> Value {
    json!({
        "memberId": MEMBER,
        "fields": { "name": name, "when": "asked", "steps": ["Open it"], "lookOut": [] },
    })
}

#[tokio::test]
async fn a_refused_skill_says_why_in_the_details() {
    let store = crate::crew::installed_for_test();
    let member = crate::crew::test_member(MEMBER);
    store.upsert_member(member, None).unwrap();

    let made = asks("crew_skill_write", new_skill("Post")).await;
    let id = made.payload.unwrap()["skill"]["id"].clone();
    let refused = asks("crew_skill_write", new_skill("post")).await;
    let err = refused.err.unwrap();
    assert_eq!(err.code, "VALIDATION_ERROR");
    assert_eq!(
        err.details.unwrap(),
        json!({ "reason": "nameTaken", "field": "name", "skillId": id })
    );
}

#[tokio::test]
async fn every_skill_request_has_its_answer() {
    crate::crew::installed_for_test();
    let of = json!({ "memberId": "nobody-here", "skillId": "none" });
    let with = |more: Value| {
        let mut payload = of.clone();
        let more = more.as_object().unwrap().clone();
        payload.as_object_mut().unwrap().extend(more);
        payload
    };
    let fields = new_skill("Post")["fields"].clone();
    for (request, payload) in [
        ("crew_skill_get", of.clone()),
        (
            "crew_skill_write",
            with(json!({ "base": 1, "fields": fields })),
        ),
        ("crew_skill_set", with(json!({ "on": true }))),
        (
            "crew_skill_answer",
            with(json!({ "offerId": "none", "keep": true })),
        ),
        (
            "crew_skill_undo",
            json!({ "changeId": "none", "undone": true }),
        ),
        ("crew_skill_file", with(json!({ "take": true }))),
        ("crew_skill_give", with(json!({ "to": [MEMBER] }))),
        ("crew_skill_delete", of.clone()),
    ] {
        let err = asks(request, payload).await.err.unwrap();
        assert_eq!(err.code, "not_found", "{request}");
        let malformed = asks(request, json!({ "memberId": 7 })).await;
        assert_eq!(malformed.err.unwrap().code, "VALIDATION_ERROR", "{request}");
    }
}
