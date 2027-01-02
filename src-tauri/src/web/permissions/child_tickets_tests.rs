use serde_json::{json, Value};

use super::*;
use crate::web::permissions::{ElicitationTickets, QuestionRendezvous, RespondOutcome};
use crate::web::sink::ClientId;

fn request(id: &str, child: bool) -> Value {
    let mut request = json!({ "agentId": "a", "sessionId": "s", "requestId": id,
        "questionId": id, "turnId": "t1", "options": [] });
    if child {
        request["subagentId"] = json!("kid");
    }
    request
}

fn ids(list: Vec<Value>) -> Vec<String> {
    list.iter()
        .map(|r| r["requestId"].as_str().unwrap().to_string())
        .collect()
}

#[test]
fn a_turn_end_leaves_child_tickets() {
    let agent = AgentId("a".into());
    for owner in [Some(&agent), None] {
        let permissions = PermissionRendezvous::default();
        permissions.register_event(&request("own", false));
        permissions.register_event(&request("kid", true));
        permissions.register_event(&request("own2", false));
        assert_eq!(permissions.release_turn("s", "t1", owner), 2);
        assert_eq!(ids(permissions.pending_requests("s")), ["kid"]);
        assert!(permissions.is_outstanding("kid"));
        // Registered after its turn ended.
        permissions.register_event(&request("late", true));
        permissions.register_event(&request("late-own", false));
        assert_eq!(ids(permissions.pending_requests("s")), ["kid", "late"]);
        assert_eq!(permissions.release_turnless("s", owner), 0);
        permissions.withdraw("late");
        permissions.withdraw("kid");
        assert!(permissions.pending_requests("s").is_empty());

        let questions = QuestionRendezvous::default();
        let elicitations = ElicitationTickets::default();
        for (id, child) in [("own", false), ("kid", true)] {
            questions.register_event(&request(id, child));
            elicitations.register_event(&request(id, child));
        }
        assert_eq!(questions.release_turn("s", owner), 1);
        assert_eq!(elicitations.release_turn("s", owner), 1);
        assert_eq!(ids(questions.pending_requests("s")), ["kid"]);
        assert_eq!(ids(elicitations.pending_requests("s")), ["kid"]);
    }
}

/// A sub-agent's request stays open over the end of its chat's turn. What the
/// chat itself asks for in its next turn can be answered all the same, and first.
#[tokio::test]
async fn an_open_child_request_keeps_no_answer_from_the_next_turn() {
    let permissions = PermissionRendezvous::default();
    permissions.register_event(&request("kid", true));
    permissions.release_turn("s", "t1", Some(&AgentId("a".into())));
    let mut own = request("own", false);
    own["turnId"] = json!("t2");
    permissions.register_event(&own);
    // So does an orchestrated sub-agent, which asks as its own agent.
    let mut other = request("other", false);
    other["agentId"] = json!("b");
    other["turnId"] = json!("t3");
    permissions.register_event(&other);

    for id in ["other", "own", "kid"] {
        let answer = permissions.try_respond(ClientId::new(), id, None).await;
        assert_eq!(answer, Ok(RespondOutcome::Resolved), "{id}");
    }
}

#[test]
fn a_cancel_releases_child_tickets_and_a_withdrawal_spares_others() {
    let permissions = PermissionRendezvous::default();
    permissions.register_event(&request("own", false));
    permissions.register_event(&request("kid", true));
    permissions.withdraw("own");
    assert_eq!(ids(permissions.pending_requests("s")), ["own", "kid"]);
    assert_eq!(
        permissions.release_agent_session("s", &AgentId("a".into())),
        2
    );
}
