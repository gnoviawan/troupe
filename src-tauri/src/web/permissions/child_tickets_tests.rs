use serde_json::json;

use super::*;
use crate::web::permissions::{ElicitationTickets, QuestionRendezvous};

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
