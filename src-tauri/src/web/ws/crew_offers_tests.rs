#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Rule offers and what was done alone, through the command path. Tests share
//! the installed crew, each with its own member.

use super::*;
use crate::web::capabilities::{ws_requirement, Requirement};
use crate::web::ws::tests::{test_env, test_outbound};

struct Host {
    env: HandlerEnv,
    crew: Arc<CrewStore>,
    member: &'static str,
}

fn host(member: &'static str) -> Host {
    let relay = Arc::new(WsRelaySink::new());
    let acp = Arc::new(AcpManager::new(vec![relay.clone()]));
    let registry = Arc::new(ProjectRegistry::new());
    let (tx, _out) = test_outbound();
    let subs = Arc::new(Subscriptions::default());
    let crew = crate::crew::installed_for_test();
    crew.upsert_member(crate::crew::test_member(member), None)
        .unwrap();
    Host {
        env: test_env(&acp, &relay, &registry, &tx, &subs),
        crew,
        member,
    }
}

impl Host {
    async fn send(&self, request: &str, command: Option<&str>, payload: Value) -> WsReply {
        let mut wire = json!({ "id": "r", "type": request, "payload": payload });
        if let Some(command) = command {
            wire["command_id"] = json!(command);
        }
        let wire = serde_json::from_value(wire).unwrap();
        Box::pin(super::super::commands::execute_request(wire, &self.env)).await
    }

    async fn ok(&self, request: &str, command: Option<&str>, payload: Value) -> Value {
        let reply = self.send(request, command, payload).await;
        assert!(reply.ok, "{request}: {reply:?}");
        reply.payload.unwrap()
    }

    async fn code(&self, request: &str, command: Option<&str>, payload: Value) -> String {
        let reply = self.send(request, command, payload).await;
        reply.err.expect("a refusal").code
    }

    fn hired_at(&self) -> u64 {
        self.crew.state().member(self.member).unwrap().created_at
    }

    /// The `n`th request of the member to edit a file, which ended in `state`.
    fn edits(&self, n: u64, state: &str) {
        let at = self.hired_at() + n;
        let mut entry = json!({
            "requestId": format!("{}-{n}", self.member), "agentId": "offers-agent",
            "sessionId": "offers-chat", "memberId": self.member, "createdAt": at,
            "toolCallId": "call", "kind": "edit", "title": "Edit notes", "toolName": "Edit",
            "options": [{ "kind": "allow_once", "optionId": "once" }],
            "preview": "", "state": state, "resolvedAt": at,
        });
        if state == "answered" {
            entry["answer"] = json!({ "optionId": "once", "at": at, "edited": false });
        }
        let entry = serde_json::from_value(entry).unwrap();
        self.crew.requests.insert(entry).unwrap();
    }

    async fn offers(&self) -> Value {
        let of_member = json!({ "memberId": self.member });
        self.ok("crew_rule_offers", None, of_member).await["offers"].clone()
    }
}

#[tokio::test]
async fn an_accepted_offer_answers_the_rule_and_is_gone() {
    let host = host("offer-yes");
    for n in 0..5 {
        host.edits(n, "answered");
    }
    let offers = host.offers().await;
    let id = offers[0]["id"].as_str().unwrap();
    assert_eq!(
        offers,
        json!([{
            "id": id, "memberId": "offer-yes", "label": "Edit", "toolName": "Edit",
            "allFilesInFolder": true, "yeses": 5, "lastAt": host.hired_at() + 4,
        }])
    );
    let request = "crew_rule_offer_answer";
    let accept = json!({ "offerId": id, "answer": "accept" });
    let made = host.ok(request, Some("offer-yes-1"), accept.clone()).await;
    assert_eq!(made["rule"]["memberId"], "offer-yes");
    assert_eq!(made["rule"]["label"], "Edit");
    assert_eq!(made["rule"]["offered"], true);
    assert_eq!(made["rule"]["match"]["toolName"], "Edit");
    assert_eq!(host.offers().await, json!([]));

    // The command again answers the same; another one finds no offer.
    let again = host.ok(request, Some("offer-yes-1"), accept.clone()).await;
    assert_eq!(again, made);
    let late = host.code(request, Some("offer-yes-2"), accept).await;
    assert_eq!(late, "not_found");
}

#[tokio::test]
async fn keep_asking_makes_no_rule() {
    let host = host("offer-no");
    for n in 0..5 {
        host.edits(n, "answered");
    }
    let id = host.offers().await[0]["id"].clone();
    let request = "crew_rule_offer_answer";
    let keep = json!({ "offerId": id, "answer": "keep_asking" });
    let answered = host.ok(request, Some("offer-no-1"), keep).await;
    assert_eq!(answered, json!({}));
    assert_eq!(host.offers().await, json!([]));
    let rules = &host.crew.state().rules;
    assert!(rules.iter().all(|rule| rule.member_id != "offer-no"));
    for (command, bad) in [
        ("offer-bad-1", json!({ "offerId": id })),
        ("offer-bad-2", json!({ "offerId": id, "answer": "maybe" })),
        (
            "offer-bad-3",
            json!({ "offerId": id, "answer": "accept", "label": "Everything" }),
        ),
    ] {
        assert_eq!(
            host.code(request, Some(command), bad).await,
            "VALIDATION_ERROR",
            "{command}"
        );
    }
}

#[tokio::test]
async fn what_was_done_alone_is_counted() {
    let host = host("alone");
    host.edits(0, "auto_allowed");
    host.edits(1, "answered");
    host.edits(2, "auto_allowed");
    let of = |since: u64| json!({ "memberId": "alone", "since": since });
    let last_at = host.hired_at() + 2;
    assert_eq!(
        host.ok("crew_done_alone", None, of(0)).await,
        json!({ "total": 2, "groups": [
            { "memberId": "alone", "label": "Edit", "count": 2, "lastAt": last_at }
        ]})
    );
    let since = host.ok("crew_done_alone", None, of(last_at)).await;
    assert_eq!(since["total"], 1);
    let none = host.ok("crew_done_alone", None, of(last_at + 1)).await;
    assert_eq!(none, json!({ "total": 0, "groups": [] }));
    let no_since = json!({ "memberId": "alone" });
    assert_eq!(
        host.code("crew_done_alone", None, no_since).await,
        "VALIDATION_ERROR"
    );
}

#[tokio::test]
async fn reads_need_view_and_an_answer_needs_write_and_a_command_id() {
    let host = host("offer-access");
    for request in ["crew_rule_offers", "crew_done_alone"] {
        assert!(matches!(ws_requirement(request), Requirement::View));
        let nobody = json!({ "memberId": "offer-nobody", "since": 0 });
        let nobody = match request {
            "crew_rule_offers" => json!({ "memberId": "offer-nobody" }),
            _ => nobody,
        };
        assert_eq!(host.code(request, None, nobody).await, "not_found");
    }
    let request = "crew_rule_offer_answer";
    assert!(matches!(ws_requirement(request), Requirement::Write));
    assert_eq!(
        host.code(request, None, json!({})).await,
        "invalid_command_id"
    );
}
